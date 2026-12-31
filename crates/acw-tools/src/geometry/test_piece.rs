//! A test piece on the gate: the blocks round one hole, seat or joint, as
//! they print, and their file for the slicer (F-513; architecture, "Test
//! pieces").
//!
//! The worker cuts a block out of the part and says how large it is and
//! whether it hangs over, as it does of a whole part. The blocks lie beside
//! each other, each as it lies in its part, and `export_plate` writes them as
//! it writes a build plate. A block is kept under what it is cut from, so
//! asking again costs nothing.

use acw_checks::{Check, Status};
use acw_core::rebuild::{lies, sha256_hex, version};
use acw_core::test_piece::{self, Side};
use acw_core::{ProjectState, display};
use acw_print::Target;
use acw_print::packing::{APART_MM, Lying, Piece as Laid};
use serde_json::{Value, json};

use super::aside::Question;
use super::checks::Failed;
use super::plates::{export_error, tell_supports};
use super::{FileLabel, Gate, Run, ToSlice};
use crate::envelope::{Outcome, Warning};
use crate::error::ToolError;
use crate::references::license_warning;
use crate::resolution;
use crate::test_piece::{Asked, Trial, Tried, feature, trial};
use crate::tools::export::VERSION_DIGITS;
use crate::tools::export_slicer_3mf;
use crate::tools::export_test_piece::{ExportedTestPiece, LEFT_OUT, SideRef, TestPieceBlock};

/// A block as the worker cut it, or the loose pin or key that goes with it.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub part: String,
    /// The feature it is cut round. `None` for a pin or a key, which prints
    /// whole.
    pub feature: Option<String>,
    pub size_mm: [f64; 3],
    pub volume_mm3: f64,
    /// Whether a slicer gives it supports.
    pub supports: bool,
    /// The worker's result for it, as of a part: its bodies with their
    /// meshes.
    pub built: Value,
    /// Its middle, from the corner of the plate.
    pub center_mm: [f64; 2],
}

/// A test piece as its parts are now.
#[derive(Debug, Clone, PartialEq)]
pub struct TestPiece {
    pub trial: Trial,
    pub blocks: Vec<Block>,
    pub target_name: String,
    pub target: Target,
    /// The hash of what lies on the plate and how.
    pub version: String,
    /// The worker's request for its file.
    request: Value,
}

impl TestPiece {
    /// Whether a block hangs over, so that the slicer needs supports.
    pub fn supports(&self) -> bool {
        self.blocks.iter().any(|block| block.supports)
    }
}

/// What the worker said of a block.
#[derive(Debug, Clone)]
pub(crate) struct Cut {
    size_mm: [f64; 3],
    volume_mm3: f64,
    supports: bool,
    built: Value,
}

impl Gate {
    /// The test piece `asked` for as `state` has it now. With [`Run::Kept`]
    /// an error while a block is not cut yet.
    pub(crate) fn test_piece_now(
        &mut self,
        state: &ProjectState,
        asked: &Asked,
        run: Run,
    ) -> Result<Option<TestPiece>, ToolError> {
        let trial = trial(state, asked)?;
        let (target_name, target) = Self::target_of(state, &asked.side.part)?;
        let mut blocks = Vec::new();
        let mut parts = Vec::new();
        let mut cut_from = Vec::new();
        let sides = trial
            .sides
            .iter()
            .map(|side| (side.part.as_str(), Some(side)));
        let whole = trial.holder.iter().map(|part| (part.as_str(), None));
        for (part, side) in sides.chain(whole) {
            let request = self.wanted(state, part)?;
            let spec = side.and_then(|side| self.spec(state, side, asked));
            let asks = match &spec {
                Some((point, numbers)) => {
                    let id = side.map_or("", |side| side.feature.as_str());
                    test_piece::cut_out(&request.request, id, point.as_deref(), *numbers)
                }
                None => request.request.clone(),
            };
            let key = json!([version(&asks), lies(&asks), asks[test_piece::CUT]]).to_string();
            let Some(cut) = self.cut(state, part, &asks, &key, run)? else {
                return Ok(None);
            };
            cut_from.push(key);
            blocks.push(Block {
                part: part.to_string(),
                feature: side.map(|side| side.feature.clone()),
                size_mm: cut.size_mm,
                volume_mm3: cut.volume_mm3,
                supports: cut.supports,
                built: cut.built,
                center_mm: [0.0; 2],
            });
            parts.push(asks);
        }
        lay(&target, &mut blocks)?;
        let version = sha256_hex(json!([target_name, cut_from]).to_string().as_bytes());
        let request = file_request(state, &target_name, &target, &version, &blocks, parts);
        Ok(Some(TestPiece {
            trial,
            blocks,
            target_name,
            target,
            version,
            request,
        }))
    }

    /// The test piece `asked` for, with every block cut.
    pub fn test_piece(
        &mut self,
        state: &ProjectState,
        asked: &Asked,
    ) -> Result<TestPiece, ToolError> {
        self.test_piece_now(state, asked, Run::All)?.ok_or_else(|| {
            ToolError::new(
                crate::error::ErrorCode::WorkerCrashed,
                "the block could not be cut out of the part",
            )
        })
    }

    /// The point and the numbers of the block round `side`. The point is the
    /// one asked for where `side` has it, as both sides of a joint the app
    /// made do.
    fn spec(
        &self,
        state: &ProjectState,
        side: &Side,
        asked: &Asked,
    ) -> Option<(Option<String>, acw_rules::test_piece::Cut)> {
        let numbers = test_piece::cut(state, &state.params().evaluate(), side)?;
        let has = |point: &String| {
            let places = state
                .part(&side.part)
                .and_then(|graph| feature(graph, &side.feature)?.get("at")?.as_array());
            places.is_some_and(|places| places.iter().any(|at| at["id"] == *point))
        };
        let point = asked
            .point
            .clone()
            .filter(|point| *side == asked.side || has(point));
        Some((point, numbers))
    }

    /// What the worker says of the block, or the whole part, that `asks` is
    /// the request of, kept under `key`.
    fn cut(
        &mut self,
        state: &ProjectState,
        part: &str,
        asks: &Value,
        key: &str,
        run: Run,
    ) -> Result<Option<Cut>, ToolError> {
        let limits = Self::limits_now(state, part)?;
        let hangs: Vec<Check> = Check::ALL.into_iter().filter(|c| c.hangs()).collect();
        let hangs = limits.concerning(asks, &hangs);
        let checks = acw_checks::worker_request(&limits, &hangs).unwrap_or_else(|| json!({}));
        let key = format!("{key} {checks}");
        match self.cuts.get(&key) {
            Some(Ok(cut)) => return Ok(Some(cut)),
            Some(Err(failed)) if failed.lasting || run != Run::All => return Err(failed.err),
            _ if run != Run::All => return Ok(None),
            _ => {}
        }
        let cut = self.cut_now(part, asks, &limits, &hangs, checks);
        self.cuts
            .put(key, cut.clone().map_err(Failed::of), self.room);
        cut.map(Some)
    }

    fn cut_now(
        &mut self,
        part: &str,
        asks: &Value,
        limits: &acw_checks::Limits,
        hangs: &[Check],
        checks: Value,
    ) -> Result<Cut, ToolError> {
        let of_part = |err: ToolError| err.in_part(part);
        let built = self.geometry.rebuild_part(asks).map_err(of_part)?;
        let unread = || {
            ToolError::new(
                crate::error::ErrorCode::WorkerCrashed,
                "the worker's answer about the block does not read",
            )
            .in_part(part)
        };
        let (size_mm, volume_mm3) = measured(&built).ok_or_else(unread)?;
        // What cannot be checked says nothing of supports.
        let supports = if checks.as_object().is_none_or(|checks| checks.is_empty()) {
            false
        } else {
            let mut call = asks.clone();
            call["checks"] = checks;
            let answer = self.geometry.check(&call).map_err(of_part)?;
            acw_checks::read_answer(limits, hangs, &answer)
                .map_err(|_| unread())?
                .iter()
                .any(|r| matches!(r.status, Status::Warn | Status::Fail))
        };
        Ok(Cut {
            size_mm,
            volume_mm3,
            supports,
            built,
        })
    }

    /// `export_test_piece@1` on the worker: the blocks beside each other as
    /// one 3MF for a slicer (F-513).
    pub fn export_test_piece(
        &mut self,
        state: &ProjectState,
        asked: &Asked,
    ) -> Result<Outcome, ToolError> {
        let piece = self.test_piece(state, asked)?;
        let side = &asked.side;
        let mut version = piece.version.clone();
        version.truncate(VERSION_DIGITS);
        let label = FileLabel {
            name: file_stem(state, side),
            version,
            resolution: state.export_resolution(),
        };
        let exported = self
            .geometry
            .export_plate(&piece.request, &label)
            .map_err(export_error)?;
        let supports = piece.supports().then_some(true);
        let mut outcome = Outcome::measured(&ExportedTestPiece {
            slicer: None,
            file: exported.file,
            version: exported.version,
            bytes: exported.bytes,
            triangles: exported.triangles,
            volume_mm3: exported.volume_mm3,
            target: piece.target_name.clone(),
            made_for: piece.target.made_for(),
            settings: export_slicer_3mf::settings(&piece.target),
            supports,
            support_angle_deg: export_slicer_3mf::support_angle_deg(supports),
            blocks: piece
                .blocks
                .iter()
                .map(|block| TestPieceBlock {
                    part: block.part.clone(),
                    feature: block.feature.clone(),
                    size_mm: block.size_mm.map(|mm| (mm * 100.0).round() / 100.0),
                })
                .collect(),
            tries: piece
                .trial
                .tried
                .iter()
                .filter_map(|Tried { part, point }| SideRef::new(part, &point.feature))
                .collect(),
        });
        if let Some(other) = &piece.trial.left_out {
            outcome
                .warnings
                .push(Warning::new(LEFT_OUT).in_part(&other.part).saying(format!(
                    "the other side, {} of part {:?}, is made for another printer or \
                         material: print a test piece of it too",
                    other.feature, other.part
                )));
        }
        let mut parts: Vec<String> = piece.blocks.iter().map(|b| b.part.clone()).collect();
        parts.dedup();
        let licenses = parts.iter().filter_map(|part| license_warning(state, part));
        outcome.warnings.extend(licenses);
        outcome.affected = parts;
        // NF-12: the made_for line names the printer, whose name came from a
        // slicer's file when it is an imported one.
        outcome.quotes_outside_text = piece.target.printer.imported.is_some();
        Ok(outcome)
    }

    /// The test piece as a slicer gets it, to work its print time out
    /// (F-510), and whether it prints with supports. `None` while a block is
    /// not cut yet, and for one that cannot be made.
    pub fn test_piece_to_slice(
        &mut self,
        state: &ProjectState,
        asked: &Asked,
    ) -> Option<(ToSlice, bool)> {
        Some(self.test_piece_file(state, asked)?.0)
    }

    /// What the worker is to be asked for that file, as
    /// [`Gate::slicer_file_question`] for a part.
    pub fn test_piece_file_question(
        &mut self,
        state: &ProjectState,
        asked: &Asked,
    ) -> Option<Question> {
        self.test_piece_file(state, asked)?.1
    }

    fn test_piece_file(
        &mut self,
        state: &ProjectState,
        asked: &Asked,
    ) -> Option<((ToSlice, bool), Option<Question>)> {
        let piece = self.test_piece_now(state, asked, Run::Kept).ok()??;
        let fine = resolution::tag(state.export_resolution());
        let supports = piece.supports();
        let mut request = piece.request;
        // The request has the blocks in their order.
        let told = supports.then(|| {
            tell_supports(&mut request, |at, _| {
                piece.blocks.get(at).is_some_and(|block| block.supports)
            })
        });
        let key = format!(
            "{}{fine} test piece {}{}",
            piece.version,
            request["metadata"],
            told.unwrap_or_default()
        );
        let file = self.files.get(&key);
        let question = file
            .is_none()
            .then(|| Question::test_piece_file(asked.clone(), request, &key));
        let to_slice = ToSlice {
            key,
            fits: true,
            target: piece.target,
            file: file.map(|kept| kept.map_err(|failed: Failed| failed.err)),
        };
        Some(((to_slice, supports), question))
    }
}

/// Lays the blocks out in a row in the middle of a plate of `target`, or
/// from its corner on where the middle leaves one no place. None is turned:
/// a printer is not equally exact along X and along Y, so a turned hole
/// would not fit as the part's does.
fn lay(target: &Target, blocks: &mut [Block]) -> Result<(), ToolError> {
    let usable = &target.printer.usable;
    let length = blocks.iter().map(|b| b.size_mm[0] + APART_MM).sum::<f64>() - APART_MM;
    let row = |from: f64, y: f64| {
        let mut others: Vec<Lying> = Vec::new();
        let mut from = from;
        for block in &*blocks {
            let [length, width, _] = block.size_mm;
            let piece = Laid {
                size_mm: [length, width],
                supports: block.supports,
            };
            let center_mm = usable.nearest_free(&piece, &others, [from + length / 2.0, y])?;
            others.push(Lying { piece, center_mm });
            from += length + APART_MM;
        }
        Some(others)
    };
    let tall = blocks
        .iter()
        .any(|b| usable.fit(b.size_mm).excess_mm[2] > 0.0);
    let [x, y] = usable.middle_mm();
    let laid = row(x - length / 2.0, y).or_else(|| row(0.0, 0.0));
    let Some(laid) = laid.filter(|_| !tall) else {
        return Err(too_large(blocks));
    };
    for (block, laid) in blocks.iter_mut().zip(laid) {
        block.center_mm = laid.center_mm;
    }
    Ok(())
}

fn too_large(blocks: &[Block]) -> ToolError {
    let part = blocks.first().map_or("", |block| block.part.as_str());
    ToolError::invalid(
        "feature",
        "the test piece does not fit on one plate of the printer",
    )
    .in_part(part)
}

/// The worker's `export_plate` request for `blocks`, whose own requests are
/// `parts`.
fn file_request(
    state: &ProjectState,
    target_name: &str,
    target: &Target,
    version: &str,
    blocks: &[Block],
    parts: Vec<Value>,
) -> Value {
    let usable = &target.printer.usable;
    let parts: Vec<Value> = blocks
        .iter()
        .zip(parts)
        .map(|(block, mut part)| {
            part["name"] = json!(called(state, &block.part, block.feature.as_deref()));
            part["pieces"] = json!([{
                "center_mm": usable.in_slicer(block.center_mm),
                "turn_deg": 0,
            }]);
            part
        })
        .collect();
    let mut metadata = export_slicer_3mf::made_for(target_name, target);
    let first = blocks.first();
    let of = first.map(|block| called(state, &block.part, block.feature.as_deref()));
    metadata.insert(
        "name".into(),
        json!(format!("Test piece {}", of.unwrap_or_default())),
    );
    metadata.insert("version".into(), json!(version));
    let mut request = json!({ "parts": parts, "metadata": metadata });
    if let Some(resolution) = resolution::worker_field(state.export_resolution()) {
        request["resolution"] = resolution;
    }
    request
}

/// What a block is called in the slicer: its part, and what it is cut round.
fn called(state: &ProjectState, part: &str, feature: Option<&str>) -> String {
    let whole = display::of_part(state, part);
    match feature {
        Some(feature) => format!("{whole}: {}", named(state, part, feature)),
        None => whole,
    }
}

/// What the feature `id` of `part` is called.
fn named(state: &ProjectState, part: &str, id: &str) -> String {
    let feature = state.part(part).and_then(|graph| feature(graph, id));
    feature.map_or_else(|| display::from_id(id), display::of_feature)
}

/// The name of the file of a test piece round `side`, before its version.
fn file_stem(state: &ProjectState, side: &Side) -> String {
    let part = display::file_stem(&display::of_part(state, &side.part), &side.part);
    format!("test-{part}-{}", side.feature)
}

/// The box and the volume of everything the worker built.
fn measured(built: &Value) -> Option<([f64; 3], f64)> {
    let bodies = built.get("bodies")?.as_object().filter(|b| !b.is_empty())?;
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    let mut volume = 0.0;
    for body in bodies.values() {
        for i in 0..3 {
            low[i] = low[i].min(body.pointer(&format!("/bbox_mm/min/{i}"))?.as_f64()?);
            high[i] = high[i].max(body.pointer(&format!("/bbox_mm/max/{i}"))?.as_f64()?);
        }
        volume += body.get("volume_mm3")?.as_f64()?;
    }
    let size = [high[0] - low[0], high[1] - low[1], high[2] - low[2]];
    Some((size, volume))
}
