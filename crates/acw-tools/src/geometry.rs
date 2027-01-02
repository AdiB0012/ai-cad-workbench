//! The rebuild gate: a change reaches the model only if every part it
//! touches still rebuilds (F-104, AD-17; architecture, "Rebuild pipeline",
//! step 7).
//!
//! Before the command path commits a hand edit or stages a call of a turn,
//! it gives the state before and after the change to [`Gate::check`]. Each
//! part whose `rebuild_part` request the change alters is rebuilt. If one
//! fails, the change is refused with the failure, which names the part, the
//! feature where the rebuild stopped and, for a reference, the face name.
//! The model stays as it was, so the last good state is always the one
//! shown, and guided recovery starts from the error (F-214).
//!
//! - **Only a change that breaks a part is refused.** A part that already
//!   failed before the change does not block it: a project opened from
//!   files, or with a newer kernel, may hold a broken part, and the user
//!   must be able to edit it step by step.
//! - **Undo and redo are not checked.** They go back to states the model
//!   held before.
//! - **Results are kept.** A rebuild is deterministic (NF-09), so its
//!   result is kept under the request's key ([`request_key`]); asking
//!   again costs nothing. The [`KEPT`] results used last are kept, and at
//!   least two for each part of the model, so a change that touches every
//!   part still finds the result it compares with.
//! - **A part that can no longer lie on its face says so** (F-506). How a
//!   part lies on the plate is no geometry, so an edit that takes the face
//!   away goes through with an `ORIENTATION_LOST` warning (AD-17). A call
//!   that lays the part on a face it cannot lie on is refused.
//! - **A reference that moved is reported** (F-106; Appendix B, 5.4). The
//!   worker says what each face reference resolved to: how many faces,
//!   their kind and, for planar faces, the way they face. When a change
//!   keeps a part working, the gate compares that report with the part's
//!   last good rebuild and warns with `REF_MOVED` for each reference that
//!   now resolves to another number of faces, another kind of face, or a
//!   face that turned. The change still goes through (AD-17). A reference
//!   that vanished stops the rebuild with `REF_NOT_FOUND`. When the last
//!   good state cannot be rebuilt for the comparison (the worker crashed or
//!   ran out of time), the change says so with `REF_CHECK_SKIPPED`.
//! - **A loft that swings out between its profiles says so** (F-101). A
//!   change that makes one do it goes through with a `LOFT_SWINGS` warning
//!   ([`swing`]).
//! - **A cut that takes nothing away says so** (F-101). A change that makes
//!   one do it goes through with a `CUTS_NOTHING` warning.
//! - **A correction from a print that no longer holds says so** (F-904). A
//!   change that gives the corrected feature another size goes through with
//!   a `CORRECTION_WAITS` warning.
//!
//! Where the parts stand is worked out here too ([`Gate::check_places`]).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use acw_core::mirrored;
use acw_core::rebuild::{Build, part_build};
use acw_core::{ProjectState, Resolution, display};
use serde_json::{Map, Value, json};

use crate::core_executor::from_core;
use crate::drawing;
use crate::envelope::{FeatureAt, Outcome as Envelope, Warning};
use crate::error::{ErrorCode, ToolError};
use crate::fit_feedback;
use crate::references::license_warning;
use crate::tools::check_printability::Orientation;
use crate::tools::export::{ExportInput, Exported, Format, NOT_A_PLATE, VERSION_DIGITS};
use crate::tools::export_slicer_3mf::{self, ExportSlicer3mfInput, ExportedForSlicer};
use crate::tools::find_faces::{FindFacesInput, FoundFace, FoundFaces, Normal};
use crate::tools::mass_properties::{MassMeasure, MassPropertiesInput};
use crate::types::Id;

mod answers;
mod apart;
mod aside;
mod balance;
mod checks;
mod collisions;
mod gltf;
pub mod guided;
mod idle;
mod loops;
mod measuring;
mod orientation;
mod passing;
mod places;
mod plates;
mod slicing;
pub mod swing;
mod test_piece;
mod vehicle;

pub use apart::{AssemblyOrder, AtPlace, ComesOut, NoWay, OrderStep, ToolWay, Unreachable};
pub use aside::{Aside, Method, Question};
pub use balance::{
    AxleLoads, Balance, Battery, CableNow, Centre, EndNow, HOLDS_POINTS, NoWeight, Run as CableRun,
    Sum, Uncounted, WANTED as WANTED_FRONT,
};
pub use checks::PartChecked;
pub(crate) use checks::rules;
pub(crate) use collisions::bends;
pub(crate) use collisions::components_in;
pub use collisions::{Collision, Collisions, Meets, NotCompared, Shape, Side, TakenIn, Touch};
pub use loops::{links, poses};
pub use orientation::PartOrientations;
pub use passing::{OnTheWay, OnTheWays, Passes};
pub use places::{Jointed, Placed};
pub use plates::{Blocked, Footprint, PieceNow, PlateNow, PlateToSlice};
pub(crate) use plates::{lying, too_tall};
pub use slicing::ToSlice;
pub use test_piece::{Block, TestPiece};
pub use vehicle::{Is, Measured, Vehicle};

/// What the name of an exported file says of its part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileLabel {
    /// What the part is called, as a file's name takes it (D-03).
    pub name: String,
    /// The first digits of the part's version (AD-14).
    pub version: String,
    /// How fine the triangles of a 3MF or STL file are (F-702).
    pub resolution: Resolution,
}

impl FileLabel {
    /// The label of `part` as `state` calls it, in the version `request` is.
    fn of(state: &ProjectState, part: &str, request: &Build) -> Self {
        // Appendix A: an export carries the version's first digits.
        let mut version = request.version().to_owned();
        version.truncate(VERSION_DIGITS);
        Self {
            name: display::file_stem(&display::of_part(state, part), part),
            version,
            resolution: state.export_resolution(),
        }
    }
}

/// Says that no other part is to be begun, since somebody waits for the ones
/// that are rebuilt now.
pub type Enough<'a> = &'a (dyn Fn() -> bool + Sync);

/// Says of a part that [`Geometry::rebuild_parts`] is done with, by its place
/// in the list and with its error if it has one, whether another is begun.
pub type GoOn<'a> = &'a (dyn Fn(usize, Option<&ToolError>) -> bool + Sync);

/// Rebuilds a part from its `rebuild_part` request (architecture, "Worker
/// API"). The app's geometry worker in a session; a stand-in in tests.
pub trait Geometry {
    /// The worker's result, or the error that stopped the rebuild. The
    /// error names the feature and, for a reference, the face name.
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError>;

    /// Rebuilds several parts and gives what each came to, in the order of
    /// `requests`: the same as [`Geometry::rebuild_part`] on one after the
    /// other, since no part reads another's shape. A geometry with several
    /// workers rebuilds them side by side (AD-12).
    ///
    /// The parts are begun in that order. Once `go_on` says no to one that
    /// is done, no other is begun; a part that was not begun is `None`.
    fn rebuild_parts(
        &mut self,
        requests: &[&Value],
        go_on: GoOn<'_>,
    ) -> Vec<Option<Result<Value, ToolError>>> {
        let mut answers: Vec<_> = requests.iter().map(|_| None).collect();
        for (at, (request, slot)) in requests.iter().zip(&mut answers).enumerate() {
            let answer = slot.insert(self.rebuild_part(request));
            if !go_on(at, answer.as_ref().err()) {
                break;
            }
        }
        answers
    }

    /// The worker's `query`: `measure@1` on the part `request` carries, as
    /// [`Geometry::rebuild_part`] takes it, with its `measure` added
    /// (F-109). A geometry that cannot measure refuses every query.
    fn query(&mut self, _request: &Value) -> Result<Value, ToolError> {
        Err(ToolError::new(
            ErrorCode::WorkerCrashed,
            "this session has no geometry worker, so nothing can be measured",
        ))
    }

    /// The worker's `read_drawing`: the closed outlines of the SVG or DXF file
    /// that `request` names, for a sketch (`add_drawing@1`, F-701). A geometry
    /// that cannot read files refuses.
    fn outlines(&mut self, _request: &Value) -> Result<Value, ToolError> {
        Err(ToolError::new(
            ErrorCode::WorkerCrashed,
            "this session has no geometry worker, so no drawing can be read",
        ))
    }

    /// The worker's `export`: the bodies of the part `request` carries, as
    /// [`Geometry::rebuild_part`] takes it, as one file in the project's
    /// `exports/`, named as `label` says (`export@1`, F-702).
    /// It replaces no file that differs (F-209). A geometry that cannot
    /// export refuses.
    fn export(
        &mut self,
        _request: &Value,
        _format: Format,
        _label: &FileLabel,
    ) -> Result<Exported, ToolError> {
        Err(ToolError::new(
            ErrorCode::WorkerCrashed,
            "this session has no geometry worker, so nothing can be exported",
        ))
    }

    /// The worker's `export` of the outline of the flat face `face` of the
    /// part `request` carries, as a DXF or an SVG (F-703), in a file named
    /// `<name>-<version>-<face>`. Its answer says what the outline shows. A
    /// geometry that cannot export refuses.
    fn export_outline(
        &mut self,
        _request: &Value,
        _face: &str,
        _format: Format,
        _label: &FileLabel,
    ) -> Result<Exported, ToolError> {
        Err(ToolError::new(
            ErrorCode::WorkerCrashed,
            "this session has no geometry worker, so nothing can be exported",
        ))
    }

    /// The bytes of the mesh that a rebuild left in the project's cache under
    /// `handle` (architecture, "Caches and meshes"), for a glTF file (F-703).
    /// `None` when it is not there, as in a geometry without a cache.
    fn mesh(&mut self, _handle: &str) -> Option<Vec<u8>> {
        None
    }

    /// The worker's `export` of a 3MF for a slicer (`export_slicer_3mf@1`,
    /// F-509): as [`Geometry::export`], with `layout` as the request's
    /// `print` field, in a file named `<name>-<version>-print.3mf`. A
    /// geometry that cannot export refuses.
    fn export_for_slicer(
        &mut self,
        _request: &Value,
        _layout: &Value,
        _label: &FileLabel,
    ) -> Result<Exported, ToolError> {
        Err(ToolError::new(
            ErrorCode::WorkerCrashed,
            "this session has no geometry worker, so nothing can be exported",
        ))
    }

    /// The worker's `export_plate`: the parts of `request`, each with where
    /// its pieces lie, as one 3MF for a slicer (`export_plate@1`, F-511), in
    /// a file named as for [`Geometry::export_for_slicer`]. A geometry that
    /// cannot export refuses.
    fn export_plate(
        &mut self,
        _request: &Value,
        _label: &FileLabel,
    ) -> Result<Exported, ToolError> {
        Err(ToolError::new(
            ErrorCode::WorkerCrashed,
            "this session has no geometry worker, so nothing can be exported",
        ))
    }

    /// Writes `bytes`, which the core made itself, as `<name>.<extension>` to
    /// the project's `exports/`, and gives the file as it is named there and
    /// its size (`export_shopping_list@1`, F-706). It replaces no file that
    /// differs (F-209). A geometry without a project refuses.
    fn save_export(
        &mut self,
        _name: &str,
        _extension: &str,
        _bytes: &[u8],
    ) -> Result<(String, u64), ToolError> {
        Err(ToolError::new(
            ErrorCode::InvalidInput,
            "this session has no project folder, so it has no exports/ to write to",
        ))
    }

    /// The worker's `check`: the print checks of the part `request`
    /// carries, as [`Geometry::rebuild_part`] takes it, with its `checks`
    /// added: each check by name with its finished limits (F-504, AD-04).
    /// A geometry that cannot check refuses.
    fn check(&mut self, _request: &Value) -> Result<Value, ToolError> {
        Err(ToolError::new(
            ErrorCode::WorkerCrashed,
            "this session has no geometry worker, so nothing can be checked",
        ))
    }

    /// The worker's `collide`: what the pairs of parts in `request` come to
    /// where they stand (F-112). A geometry that cannot compare refuses.
    fn collide(&mut self, _request: &Value) -> Result<Value, ToolError> {
        Err(ToolError::new(
            ErrorCode::WorkerCrashed,
            "this session has no geometry worker, so no two parts can be compared",
        ))
    }

    /// The worker's `apart`: what stands in the way of the parts in `request`
    /// and of the tools for their screws and inserts, when they are taken
    /// apart (F-112). A geometry that cannot look refuses.
    fn apart(&mut self, _request: &Value) -> Result<Value, ToolError> {
        Err(ToolError::new(
            ErrorCode::WorkerCrashed,
            "this session has no geometry worker, so nobody can say how the parts come apart",
        ))
    }

    /// The worker's `motion`: where the pairs of parts in `request` run into
    /// each other while a joint moves, and how near they come (F-113). A
    /// geometry that cannot look refuses.
    fn motion(&mut self, _request: &Value) -> Result<Value, ToolError> {
        Err(ToolError::new(
            ErrorCode::WorkerCrashed,
            "this session has no geometry worker, so nobody can say where the parts go",
        ))
    }

    /// Who answers the questions the caller asks while it lets go of the
    /// model, such as the print checks after a commit ([`Aside`]). A
    /// geometry with one worker has nobody for them: they are asked with
    /// [`Geometry::check`] and [`Geometry::query`], as part of a command.
    fn aside(&self) -> Option<Arc<dyn Aside>> {
        None
    }

    /// How often the worker behind it was started; 0 without one. The first
    /// call after a start waits for the kernel to load, which is no part of
    /// a rebuild's own time.
    fn starts(&self) -> u32 {
        0
    }
}

/// No geometry worker: every rebuild is refused. A session that cannot
/// start the worker can change parameters no part uses, but no part.
pub struct NoWorker;

impl Geometry for NoWorker {
    fn rebuild_part(&mut self, _request: &Value) -> Result<Value, ToolError> {
        Err(ToolError::new(
            ErrorCode::WorkerCrashed,
            "this session has no geometry worker, so no part can be rebuilt",
        ))
    }
}

/// Takes every request as built, without building it: for tests and tools
/// that never touch geometry.
pub struct Unchecked;

impl Geometry for Unchecked {
    fn rebuild_part(&mut self, _request: &Value) -> Result<Value, ToolError> {
        Ok(Value::Null)
    }
}

/// How many rebuild results the gate keeps at least. A model with more
/// than half as many parts keeps two for each part.
pub const KEPT: usize = 64;

/// How many faces one answer lists of a part that holds a file the user
/// brought in: a model, or a drawing with a face for each curve (F-700, F-701).
const FILE_FACES: usize = 60;

/// For how long one look at the model begins with another part that waits for
/// its rebuild. The window shows the parts once the look has ended.
const BUILD_FOR: Duration = Duration::from_millis(500);

/// What a rebuild came to. Whoever reads the result shares it with the gate.
pub type Rebuilt = Result<Arc<Value>, ToolError>;

/// A rebuild the gate keeps, and when it was used last.
struct Used {
    outcome: Rebuilt,
    at: u64,
}

/// The geometry and the results it gave.
pub struct Gate {
    geometry: Box<dyn Geometry + Send>,
    kept: BTreeMap<String, Used>,
    /// How often a kept result was used.
    uses: u64,
    /// How often a result was kept or let go. What was worked out from the
    /// kept results holds while it stays the same.
    turns: u64,
    /// How many results `kept` holds at most.
    room: usize,
    /// The worker checks' results, by part version, check and limits.
    checks: acw_checks::Kept<checks::Failed>,
    /// The ways to lay a part on the plate, as the worker measured them, by
    /// part version and what was asked (F-506).
    ways: acw_checks::Kept<checks::Failed, acw_checks::orientation::Ways>,
    /// What each pair of placed parts came to, as the worker compared them
    /// (F-112).
    pairs: collisions::Pairs,
    /// Each placed part's shape as those questions take it, by part, with the
    /// key of the request it was made of.
    solids: BTreeMap<String, (String, Arc<collisions::Solid>)>,
    /// What stands in the way when the placed parts are taken apart (F-112).
    apart: apart::Dismantling,
    /// How far parts that lean reach where they stand (F-411).
    boxes: vehicle::Boxes,
    /// Where the parts go when the joints move, and what they meet there
    /// (F-113).
    passing: passing::Passing,
    /// What the car weighed when somebody last asked (F-406).
    weighed: balance::Weighed,
    /// The files the worker wrote for a slicer to work the print time out
    /// from, by name in the project's cache (F-510).
    files: acw_checks::Kept<checks::Failed, String>,
    /// The blocks the worker cut out of parts for a test piece, by what they
    /// are cut from (F-513).
    cuts: acw_checks::Kept<checks::Failed, test_piece::Cut>,
    /// How long the parts print, for the file of the shopping list
    /// ([`Gate::set_print_times`]).
    pub(crate) times: crate::shopping::PrintTimes,
}

/// How far a look at a part goes for what the gate has not kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Run {
    /// Nothing is made: what is not kept waits.
    Kept,
    /// The rebuild is made. What only the worker's checks can say waits, as
    /// a [`Question`].
    Rebuild,
    /// The rebuild is made and the worker is asked.
    All,
}

/// What the part as it was before a change came to.
enum Last {
    /// The change adds the part.
    Absent,
    Built(Arc<Value>),
    /// The part's own failure: the core could not make its request, or the
    /// kernel stopped at a feature.
    Failed,
    /// The worker crashed or ran out of time, or failed at no feature, so
    /// whether the part worked is not known.
    Unknown(ToolError),
}

/// What the viewport has of one part (F-109).
#[derive(Debug, Clone, PartialEq)]
pub enum Shown {
    /// The core could not make the part's request: its graph breaks a rule
    /// of Appendix B, section 6, or a parameter does not resolve.
    Refused(ToolError),
    /// The part's request, by its key ([`request_key`]), and the rebuild of
    /// it: kept from earlier, or made now when asked for. `None` when
    /// neither.
    Request {
        key: String,
        outcome: Option<Rebuilt>,
    },
}

/// What a part's request came to in one state.
enum Request {
    /// The state has no such part.
    Absent,
    Made(Arc<Build>),
    /// The core could not make the request: the graph breaks a rule of
    /// Appendix B, section 6, or a parameter does not resolve.
    Refused(ToolError),
}

impl Request {
    fn made(&self) -> Option<&Build> {
        match self {
            Self::Made(build) => Some(build),
            Self::Absent | Self::Refused(_) => None,
        }
    }
}

/// What the rebuilds came to that were made together, by the requests' keys.
type Made = BTreeMap<String, Rebuilt>;

impl Gate {
    pub fn new(geometry: Box<dyn Geometry + Send>) -> Self {
        Self {
            geometry,
            kept: BTreeMap::new(),
            uses: 0,
            turns: 0,
            room: KEPT,
            checks: acw_checks::Kept::default(),
            ways: acw_checks::Kept::default(),
            files: acw_checks::Kept::default(),
            cuts: acw_checks::Kept::default(),
            times: crate::shopping::PrintTimes::new(),
            pairs: collisions::Pairs::default(),
            solids: BTreeMap::new(),
            apart: apart::Dismantling::default(),
            boxes: vehicle::Boxes::default(),
            passing: passing::Passing::default(),
            weighed: balance::Weighed::default(),
        }
    }

    /// Refuse the change from `before` to `after` if it makes a part fail
    /// that rebuilt before it, or that it adds, or if it lays a part on a
    /// face the part cannot lie on (F-506). The error names the part.
    /// A change that passes comes with a `REF_MOVED` warning for each
    /// reference that moved, by part and in the order the rebuild met them,
    /// an `ORIENTATION_LOST` one for each part that can no longer lie on its
    /// face, a `LOFT_SWINGS` one for each loft that now swings out too far, a
    /// `CUTS_NOTHING` one for each cut that now takes nothing away, and a
    /// `CORRECTION_WAITS` one for each feature that a correction from a
    /// print no longer holds for.
    ///
    /// Beside them stand the parts the change rebuilds, by id: a change of a
    /// parameter or of an interface reaches parts it does not name (F-119).
    pub fn check(
        &mut self,
        before: &ProjectState,
        after: &ProjectState,
    ) -> Result<(Vec<Warning>, Vec<String>), ToolError> {
        self.make_room(after);
        let values_before = before.params().evaluate();
        let values_after = after.params().evaluate();
        let mut made = self.rebuild_altered((before, &values_before), (after, &values_after));
        let mut outcome = |gate: &mut Self, build: &Build| {
            made.remove(build.key())
                .unwrap_or_else(|| gate.rebuild(build))
        };
        let mut warnings = Vec::new();
        let mut rebuilt = Vec::new();
        for id in mirrored::originals_first(after) {
            let now = Self::request(after, id, &values_after);
            if matches!(now, Request::Absent) {
                continue;
            }
            // What is to say of a part's features is said once, of the
            // original and not of its mirror image or its pieces too.
            let own = mirrored::original(after, id).is_none();
            // The new size may draw the feature as the correction did, so
            // this comes before the look at what the worker would make.
            if own {
                let waits = fit_feedback::waits_now(before, after, id).into_iter();
                warnings.extend(waits.filter(|warning| {
                    let feature = warning.feature.as_deref().unwrap_or_default();
                    acw_core::pieces::owner(after, id, feature) == id
                }));
            } else {
                warnings.extend(crate::mirrored::same_on_both_now(before, after, id));
            }
            let was = Self::request(before, id, &values_before);
            if let (Request::Made(old), Request::Made(request)) = (&was, &now)
                && old.key() == request.key()
            {
                continue;
            }
            rebuilt.push(id.to_string());
            // The part as it was comes first: its result is what the change
            // is compared with, and asking for it first keeps it among the
            // kept results while the new one goes in.
            let last = match &was {
                Request::Absent => Last::Absent,
                Request::Refused(_) => Last::Failed,
                Request::Made(old) => match outcome(self, old) {
                    Ok(result) => Last::Built(result),
                    Err(err) if lasting(&err) => Last::Failed,
                    Err(err) => Last::Unknown(err),
                },
            };
            let failure = match &now {
                Request::Absent => continue,
                Request::Refused(err) => err.clone(),
                Request::Made(request) => match outcome(self, request) {
                    Ok(result) => {
                        let old = match &was {
                            Request::Made(old) => Some(old.lies()),
                            Request::Absent | Request::Refused(_) => None,
                        };
                        let last_good = match &last {
                            Last::Built(last) => Some(last.as_ref()),
                            Last::Absent | Last::Failed | Last::Unknown(_) => None,
                        };
                        let laid = old != Some(request.lies());
                        warnings.extend(orientation::lost_now(id, laid, last_good, &result)?);
                        if !own {
                            continue;
                        }
                        warnings.extend(swing::too_far_now(id, last_good, &result));
                        warnings.extend(idle::misses_now(id, last_good, &result));
                        match &last {
                            Last::Built(last) => warnings.extend(moved(id, last, &result)),
                            // A part that failed before, or that the change
                            // adds, has no references to compare with.
                            Last::Absent | Last::Failed => {}
                            Last::Unknown(err) => {
                                warnings.push(Warning::new("REF_CHECK_SKIPPED").in_part(id).saying(
                                    format!(
                                        "the part as it was before this change could not be \
                                     rebuilt, so its references were not compared: {}",
                                        err.message
                                    ),
                                ))
                            }
                        }
                        continue;
                    }
                    Err(err) => err,
                },
            };
            // A failure that is not the part's own says nothing about the
            // part, so the change cannot be shown to be harmless.
            if !matches!(last, Last::Failed) {
                let mut failure = failure;
                failure.part.get_or_insert_with(|| id.to_string());
                return Err(failure);
            }
        }
        rebuilt.sort_unstable();
        Ok((warnings, rebuilt))
    }

    /// Rebuilds what [`Gate::check`] looks at next, side by side where the
    /// geometry can (AD-12, NF-03): the parts the change alters, first as
    /// they were and then as they are. The gate looks at them one by one
    /// afterwards, so its answer is the same with any number of workers.
    fn rebuild_altered(
        &mut self,
        (before, values_before): (&ProjectState, &acw_core::Evaluation),
        (after, values_after): (&ProjectState, &acw_core::Evaluation),
    ) -> Made {
        let altered: Vec<(Request, Request)> = mirrored::originals_first(after)
            .into_iter()
            .map(|id| {
                let was = Self::request(before, id, values_before);
                (was, Self::request(after, id, values_after))
            })
            // The gate goes no further than a part that has no request now
            // and had one, or that is new.
            .take_while(|parts| {
                !matches!(
                    parts,
                    (Request::Absent | Request::Made(_), Request::Refused(_))
                )
            })
            .filter(|(was, now)| was.made().map(Build::key) != now.made().map(Build::key))
            .collect();
        let was: Vec<&Build> = altered.iter().filter_map(|(was, _)| was.made()).collect();
        let mut made = self.rebuild_all(&was, &|_, _| true);
        let failed: Vec<bool> = altered
            .iter()
            .map(|(was, _)| match was {
                Request::Absent => false,
                Request::Refused(_) => true,
                Request::Made(build) => made
                    .get(build.key())
                    .cloned()
                    .or_else(|| self.kept(build.key()))
                    .is_some_and(|last| last.as_ref().is_err_and(lasting)),
            })
            .collect();
        let now: Vec<&Build> = altered.iter().filter_map(|(_, now)| now.made()).collect();
        // A part that fails now and did not before refuses the change.
        made.extend(self.rebuild_all(&now, &|at, err| err.is_none() || failed[at]));
        made
    }

    /// [`Gate::check`] for a change that brings a kept version back
    /// (F-114). What the version holds was looked at when it was made, and
    /// comparing it with what stands there now says nothing. A part that
    /// fails comes back as it was kept, with a `KEPT_BROKEN` warning: else
    /// nobody could go back to a project with such a part. Only trouble of
    /// the worker's own refuses the change.
    pub fn check_kept(
        &mut self,
        before: &ProjectState,
        after: &ProjectState,
    ) -> Result<(Vec<Warning>, Vec<String>), ToolError> {
        self.make_room(after);
        let values_before = before.params().evaluate();
        let values_after = after.params().evaluate();
        let parts: Vec<(&str, Request, Request)> = after
            .part_ids()
            .map(|id| {
                let was = Self::request(before, id, &values_before);
                (id, was, Self::request(after, id, &values_after))
            })
            .collect();
        let altered: Vec<&Build> = parts
            .iter()
            .filter(|(_, was, now)| was.made().map(Build::key) != now.made().map(Build::key))
            .filter_map(|(_, _, now)| now.made())
            .collect();
        let mut made = self.rebuild_all(&altered, &|_, err| err.is_none_or(lasting));
        let mut warnings = Vec::new();
        let mut rebuilt = Vec::new();
        for (id, was, now) in parts {
            let failure = match now {
                Request::Absent => continue,
                Request::Refused(err) => {
                    if matches!(&was, Request::Refused(was) if was.message == err.message) {
                        continue;
                    }
                    err
                }
                Request::Made(request) => {
                    if matches!(&was, Request::Made(was) if was.key() == request.key()) {
                        continue;
                    }
                    let outcome = made
                        .remove(request.key())
                        .unwrap_or_else(|| self.rebuild(&request));
                    match outcome {
                        Ok(_) => {
                            rebuilt.push(id.to_string());
                            continue;
                        }
                        Err(err) if lasting(&err) => err,
                        Err(mut err) => {
                            err.part.get_or_insert_with(|| id.to_string());
                            return Err(err);
                        }
                    }
                }
            };
            rebuilt.push(id.to_string());
            let mut warning = Warning::new("KEPT_BROKEN").in_part(id);
            warning.feature.clone_from(&failure.feature);
            warnings.push(warning.saying(failure.message.clone()));
        }
        Ok((warnings, rebuilt))
    }

    /// What a feature's part measures after a change (Appendix A, 2.2):
    /// the part's volume and box over every body it holds, how the volume
    /// changed, and the names the change made for the feature, which the
    /// catalogue's example shows empty for an edit that keeps them. A
    /// helper body a `boolean` used up is gone from the result, and counts
    /// in the body it went into (Appendix B, section 4.3). It reads the
    /// results [`Gate::check`] kept, so a change the gate passed costs no
    /// rebuild. A part that did not rebuild before the change counts as
    /// empty then, and every name its feature has now is new. The error
    /// says why there are no measurements, such as a part with no body
    /// left. A smooth loft also says how far it swings out ([`swing`]).
    pub fn measure(
        &mut self,
        before: &ProjectState,
        after: &ProjectState,
        at: &FeatureAt,
    ) -> Result<Map<String, Value>, String> {
        let result = match Self::request(after, &at.part, &after.params().evaluate()) {
            Request::Made(request) => self.rebuild(&request).map_err(|e| e.message.clone())?,
            Request::Absent => return Err(format!("there is no part {:?}", at.part)),
            Request::Refused(err) => return Err(err.message.clone()),
        };
        let was = match Self::request(before, &at.part, &before.params().evaluate()) {
            Request::Made(request) => self.rebuild(&request).ok(),
            Request::Absent | Request::Refused(_) => None,
        };
        let names = |r: &Value| {
            if at.whole_part {
                all_names(r)
            } else {
                names_of(r, &at.feature)
            }
        };
        let had = was.as_deref().map(names).unwrap_or_default();
        let faces_made = names(&result).into_iter();
        let faces_made = drawing::runs(faces_made.filter(|name| !had.contains(name)).collect());
        // A part that has held standard parts only is no body to measure
        // (F-401); one that lost its last body has no measurements.
        let no_body = was.iter().chain([&result]).all(|r| part_size(r).is_none())
            && was.iter().chain([&result]).any(|r| has_standard_parts(r));
        if at.faces_only
            && let Some(measured) = imported(&result, &at.feature)
        {
            return Ok(measured);
        }
        if at.faces_only || no_body {
            return Ok(Map::from_iter([("faces_made".into(), json!(faces_made))]));
        }
        let (volume, bbox) = part_size(&result)
            .ok_or_else(|| format!("part {:?} has no body after this change", at.part))?;
        let was_volume = was.as_deref().and_then(part_size).map_or(0.0, |(v, _)| v);
        let measure = json!({
            "volume_mm3": volume,
            "volume_change_mm3": volume - was_volume,
            "bbox_mm": bbox,
            "faces_made": faces_made,
        });
        match measure {
            Value::Object(mut map) => {
                map.extend(swing::measured(&result, &at.feature));
                map.extend(guided::measured(&result, &at.feature));
                Ok(map)
            }
            _ => Err("the measurements are not an object".to_string()),
        }
    }

    /// Each part of `state` as the viewport shows it, in the state's order
    /// of parts. It reads only kept results, except for the parts `build`
    /// names: those are rebuilt when no result is kept, as many as are begun
    /// within half a second and before `enough` says so, and at least one.
    /// The view checks nothing; a rebuild it makes is kept as the gate's own
    /// are, so the next change finds it.
    pub fn shown(
        &mut self,
        state: &ProjectState,
        build: &[&str],
        enough: Enough<'_>,
    ) -> Vec<(String, Shown)> {
        // A project may open with more parts than any change has brought yet.
        self.make_room(state);
        let values = state.params().evaluate();
        let parts: Vec<(&str, Request)> = state
            .part_ids()
            .map(|id| (id, Self::request(state, id, &values)))
            .collect();
        let builds: Vec<&Build> = parts
            .iter()
            .filter(|(id, _)| build.contains(id))
            .filter_map(|(_, request)| request.made())
            .collect();
        let began = Instant::now();
        let mut made = self.rebuild_all(&builds, &|_, _| began.elapsed() < BUILD_FOR && !enough());
        let mut shown = Vec::new();
        for (id, request) in parts {
            let part = match request {
                Request::Absent => continue,
                Request::Refused(err) => Shown::Refused(err),
                Request::Made(request) => Shown::Request {
                    key: request.key().to_owned(),
                    outcome: (made.remove(request.key())).or_else(|| self.kept(request.key())),
                },
            };
            shown.push((id.to_string(), part));
        }
        shown
    }

    /// Keeps at least two results for each part of `state`: its new one and
    /// its last good one.
    fn make_room(&mut self, state: &ProjectState) {
        self.room = self.room.max(2 * state.part_ids().count());
    }

    fn request(state: &ProjectState, id: &str, values: &acw_core::Evaluation) -> Request {
        match part_build(state, id, values) {
            Ok(Some(build)) => Request::Made(build),
            Ok(None) => Request::Absent,
            Err(err) => Request::Refused(from_core(err)),
        }
    }

    /// `mass_properties@1` on `input`'s part of `state` (F-600): the
    /// kernel's measurements of the part's bodies, kept from its rebuild or
    /// made now, weighed for the target the part is made for
    /// ([`crate::mass`]). A part without a target, or whose target cannot
    /// be used, has no material, so its mass is not known: the error says
    /// so and how to set one. Its error list has no kernel failure, so a
    /// part that does not rebuild is reported as invalid input.
    pub fn mass_properties(
        &mut self,
        state: &ProjectState,
        input: &MassPropertiesInput,
    ) -> Result<Envelope, ToolError> {
        let part = input.part.as_str();
        if state.part(part).is_none() {
            return Err(ToolError::invalid(
                "part",
                format!("there is no part {part:?}"),
            ));
        }
        let unknown = |message: String| ToolError::invalid("part", message).in_part(part);
        // What it weighs as a print says nothing of a steel rod.
        if state.is_bought(part) {
            return Err(unknown(format!(
                "{part} is bought, and the project does not say what it is made of, so its mass \
                 is not known"
            )));
        }
        let target = match crate::target::made_for(state, part) {
            None => {
                return Err(unknown(format!(
                    "{part} is made for no target, so its material is not known: set one with set_target"
                )));
            }
            Some((name, Err(err))) => {
                return Err(unknown(format!(
                    "{part} is made for {name}, which cannot be used, so its material is not known: {err}"
                )));
            }
            Some((_, Ok(target))) => target,
        };
        let result = match self.rebuilt(state, part) {
            Ok(Some(result)) => result,
            Ok(None) => {
                return Err(ToolError::invalid(
                    "part",
                    format!("there is no part {part:?}"),
                ));
            }
            Err(err) => return Err(weigh_error(part, err)),
        };
        let weight =
            crate::mass::weigh(&result, &target, input.infill_pct.map(|p| p.0)).map_err(|why| {
                match why {
                    crate::mass::Unweighed::NoBody => unknown(format!("{part} {why}")),
                    crate::mass::Unweighed::Refused(why) => {
                        unknown(format!("{part} cannot be weighed: {why}"))
                    }
                }
            })?;
        let mut outcome = Envelope::measured(&MassMeasure::from(weight));
        outcome.affected = vec![part.to_string()];
        Ok(outcome)
    }

    /// [`Geometry::save_export`].
    pub(crate) fn save_export(
        &mut self,
        name: &str,
        extension: &str,
        bytes: &[u8],
    ) -> Result<(String, u64), ToolError> {
        self.geometry.save_export(name, extension, bytes)
    }

    /// `export@1` on the worker, on `input`'s part of `state` (F-702). The
    /// version in the file's name is the part's own in `state` (AD-14), so
    /// an export from a turn's workspace is named after what the turn
    /// built. The part goes out as it was modeled unless the call asks for
    /// the way it prints best (F-506).
    pub fn export_part(
        &mut self,
        state: &ProjectState,
        input: &ExportInput,
    ) -> Result<Envelope, ToolError> {
        let part = input.part.as_ref().map(Id::as_str);
        if input.format == Format::Glb {
            return self.export_gltf(state, part);
        }
        let part = part.ok_or_else(|| ToolError::invalid("part", "name the part"))?;
        let request = match Self::request(state, part, &state.params().evaluate()) {
            Request::Made(request) => request,
            Request::Absent => return Err(no_part(part)),
            Request::Refused(err) => return Err(export_error(part, err)),
        };
        if let Some(face) = &input.face {
            return self.export_face(state, part, &request, face.as_str(), input.format);
        }
        // The part as modeled is another CAD tool's; only a call that says
        // `best` turns it.
        let wanted = input.orientation.unwrap_or(Orientation::AsModeled);
        let request = self
            .laid(state, part, request, Some(wanted))
            .map_err(|err| export_error(part, err))?;
        let label = FileLabel::of(state, part, &request);
        let exported = self
            .geometry
            .export(&request.request, input.format, &label)
            .map_err(|err| export_error(part, err))?;
        let mut outcome = Envelope::measured(&exported);
        outcome.affected = vec![part.to_string()];
        outcome.warnings.extend(license_warning(state, part));
        Ok(outcome)
    }

    /// The outline of the flat face `face` of `part`, a name or an alias, in
    /// `format` (F-703), as the part is modeled. An outline of a part that is
    /// not the same all the way through comes with [`NOT_A_PLATE`].
    fn export_face(
        &mut self,
        state: &ProjectState,
        part: &str,
        request: &Build,
        face: &str,
        format: Format,
    ) -> Result<Envelope, ToolError> {
        let behind = state
            .part(part)
            .and_then(|graph| graph.get("aliases")?.get(face)?.as_str());
        let name = behind.unwrap_or(face);
        let label = FileLabel::of(state, part, request);
        let exported = self
            .geometry
            .export_outline(&request.request, name, format, &label)
            .map_err(|err| outline_error(part, err))?;
        let same_through = (exported.outline.as_ref()).is_some_and(|o| o.thickness_mm.is_some());
        let mut outcome = Envelope::measured(&exported);
        outcome.affected = vec![part.to_string()];
        if !same_through {
            outcome.warnings.push(
                Warning::new(NOT_A_PLATE)
                    .in_part(part)
                    .at_reference(face)
                    .saying(format!(
                        "{part} is not the same all the way through below this face: it has a \
                         pocket, a step, a slope or a hole from the side. Cut from a sheet along \
                         this outline, it comes out without them, and what is only a pocket \
                         here goes all the way through"
                    )),
            );
        }
        outcome.warnings.extend(license_warning(state, part));
        Ok(outcome)
    }

    /// Whether `part` of `state` rebuilds with a body, before `record_print`
    /// records a print of it (F-903, Appendix A, 2.16). The part as the
    /// kernel cannot make it, or with no body, such as a new part or one of
    /// standard parts only, is not what was printed. The gate's kept result
    /// answers where it has one, as for the viewport's rebuilds. A missing
    /// part, and one whose features do not resolve, the core's executor
    /// names.
    pub fn printable(&mut self, state: &ProjectState, part: &str) -> Result<(), ToolError> {
        let request = match Self::request(state, part, &state.params().evaluate()) {
            Request::Made(request) => request,
            Request::Absent | Request::Refused(_) => return Ok(()),
        };
        let rebuilt = self.rebuild(&request).map_err(|err| {
            let mut refused = ToolError::invalid(
                "part",
                format!(
                    "the part does not rebuild, so it is not what was printed: {}",
                    err.message
                ),
            )
            .in_part(part);
            if let Some(feature) = &err.feature {
                refused = refused.at_feature(feature);
            }
            refused
        })?;
        let has_body = rebuilt
            .get("bodies")
            .and_then(Value::as_object)
            .is_some_and(|bodies| !bodies.is_empty());
        if has_body {
            Ok(())
        } else {
            Err(ToolError::invalid(
                "part",
                "the part has no body yet, so nothing of it was printed",
            )
            .in_part(part))
        }
    }

    /// `export_slicer_3mf@1` on the worker, on `input`'s part of `state`
    /// (F-509). The part goes out as it lies on the plate (F-506), onto the
    /// middle of the plate of the target it is made for. The core decides
    /// the placement and every word of the file's metadata from the values
    /// `targets.lock` pins (AD-04, AD-13); the worker writes the file.
    pub fn export_slicer_part(
        &mut self,
        state: &ProjectState,
        input: &ExportSlicer3mfInput,
    ) -> Result<Envelope, ToolError> {
        let part = input.part.as_str();
        let request = match Self::request(state, part, &state.params().evaluate()) {
            Request::Made(request) => request,
            Request::Absent => {
                return Err(ToolError::invalid(
                    "part",
                    format!("there is no part {part:?}"),
                ));
            }
            Request::Refused(err) => return Err(export_error(part, err)),
        };
        crate::references::to_print(state, part)?;
        let (name, target) = match crate::target::made_for(state, part) {
            Some((name, Ok(target))) => (name, target),
            Some((name, Err(err))) => {
                let err = ToolError::invalid(
                    "part",
                    format!(
                        "the target {name} that {part} is made for cannot be used: {err}; \
                         set it again with set_target"
                    ),
                )
                .in_part(part);
                // NF-12: the error may quote an imported printer's name.
                return Err(if crate::target::imported_printer(state, &name) {
                    err.quoting_outside_text()
                } else {
                    err
                });
            }
            None => {
                return Err(ToolError::invalid(
                    "part",
                    format!(
                        "{part} is made for no printer, so the file has no plate to go on; \
                         set the project's target with set_target"
                    ),
                )
                .in_part(part));
            }
        };
        let request = self
            .laid(state, part, request, input.orientation)
            .map_err(|err| export_error(part, err))?;
        let label = FileLabel::of(state, part, &request);
        // F-802: how the part lies, from the kept rebuild, picks its place on
        // the plate clear of the exclusion zones, and its turn about Z, or
        // says why it has none.
        let rebuilt = self
            .rebuild(&request)
            .map_err(|err| export_error(part, err))?;
        let (placed, layout) = on_plate(state, part, &request, &rebuilt, &name, &target);
        let settings = export_slicer_3mf::settings(&target);
        let supports = self.wants_supports(state, part, &request).then_some(true);
        let exported = self
            .geometry
            .export_for_slicer(&request.request, &layout, &label)
            .map_err(|err| export_error(part, err))?;
        let mut outcome = Envelope::measured(&ExportedForSlicer {
            file: exported.file,
            version: exported.version,
            bytes: exported.bytes,
            triangles: exported.triangles,
            volume_mm3: exported.volume_mm3,
            target: name,
            made_for: target.made_for(),
            settings,
            supports,
            support_angle_deg: export_slicer_3mf::support_angle_deg(supports),
            slicer_move_mm: placed.slicer_move_mm,
            turn_deg: (placed.turn_deg != 0).then_some(placed.turn_deg),
        });
        // A part goes beside the middle only where the middle is not clear.
        if placed.slicer_move_mm.is_some() {
            outcome
                .warnings
                .push(export_slicer_3mf::moved_into_the_way(part, part));
        }
        if let Some(problem) = placed.problem {
            outcome
                .warnings
                .push(Warning::new("DOES_NOT_FIT").in_part(part).saying(problem));
        }
        outcome.warnings.extend(license_warning(state, part));
        outcome.affected = vec![part.to_string()];
        // NF-12: the made_for line, and a warning, name the printer; an
        // imported printer's name came from a slicer's file.
        outcome.quotes_outside_text = target.printer.imported.is_some();
        Ok(outcome)
    }

    /// The rebuild of `part` in `state`: kept from earlier, or made now.
    /// `None` when `state` has no such part. Verify reads its measurements
    /// (F-204, AD-18).
    pub fn rebuilt(
        &mut self,
        state: &ProjectState,
        part: &str,
    ) -> Result<Option<Arc<Value>>, ToolError> {
        match Self::request(state, part, &state.params().evaluate()) {
            Request::Made(request) => self.rebuild(&request).map(Some),
            Request::Absent => Ok(None),
            Request::Refused(err) => Err(err),
        }
    }

    /// Whether `part` of `state` rebuilds, for a state that is only tried:
    /// Verify moves a size to see that the model follows. The result is not
    /// kept, so it takes no room from the results the model needs.
    pub(crate) fn rebuilds(&mut self, state: &ProjectState, part: &str) -> Result<(), ToolError> {
        match Self::request(state, part, &state.params().evaluate()) {
            Request::Made(request) => match self.kept(request.key()) {
                Some(outcome) => outcome.map(|_| ()),
                None => self.geometry.rebuild_part(&request.request).map(|_| ()),
            },
            Request::Absent => Ok(()),
            Request::Refused(err) => Err(err),
        }
    }

    /// Whether `part` rebuilds from another request in `after` than in
    /// `before`, so its geometry may differ.
    pub(crate) fn differs(before: &ProjectState, after: &ProjectState, part: &str) -> bool {
        let now = Self::key_of(after, part);
        now.is_none() || now != Self::key_of(before, part)
    }

    /// Whether `part` is new in `after`, or rebuilds there from another
    /// request. One that has no request in `after` is neither: it may have
    /// been so before.
    pub(crate) fn reshaped(before: &ProjectState, after: &ProjectState, part: &str) -> bool {
        let now = Self::key_of(after, part);
        now.is_some() && now != Self::key_of(before, part)
    }

    /// The key of the request `part` rebuilds from, when there is one.
    fn key_of(state: &ProjectState, part: &str) -> Option<String> {
        match Self::request(state, part, &state.params().evaluate()) {
            Request::Made(request) => Some(request.key().to_owned()),
            Request::Absent | Request::Refused(_) => None,
        }
    }

    /// A query of the worker on `part` of `state`, with `measure` as the
    /// worker's `query` takes it, such as `{"what": "radius", "refs": [...]}`
    /// (F-109). Verify measures with it (F-204, AD-18).
    pub fn query(
        &mut self,
        state: &ProjectState,
        part: &str,
        measure: Value,
    ) -> Result<Value, ToolError> {
        let mut request = match Self::request(state, part, &state.params().evaluate()) {
            Request::Made(build) => build.request.clone(),
            Request::Absent => {
                return Err(ToolError::invalid(
                    "part",
                    format!("there is no part {part:?}"),
                ));
            }
            Request::Refused(err) => return Err(err),
        };
        if let Some(fields) = request.as_object_mut() {
            fields.insert("measure".into(), measure);
        }
        self.geometry.query(&request)
    }

    /// The outlines of a file of the user's ([`Geometry::outlines`]).
    pub(crate) fn outlines(&mut self, request: &Value) -> Result<Value, ToolError> {
        self.geometry.outlines(request)
    }

    /// `find_faces@1` on the worker, on `input`'s part of `state` (F-106).
    /// The worker lists every face name of the part with what its faces
    /// are; the core keeps the names that match every filter the call
    /// gives, and adds their aliases. With `near_mm`, only the names nearest
    /// the point are kept: those within [`NEAR_TIE_MM`] of the nearest.
    /// The answer is sorted by name (NF-09).
    pub fn find_faces(
        &mut self,
        state: &ProjectState,
        input: &FindFacesInput,
    ) -> Result<Envelope, ToolError> {
        let part = input.part.as_str();
        let values = state.params().evaluate();
        let graph = state
            .part(part)
            .ok_or_else(|| ToolError::invalid("part", format!("there is no part {part:?}")))?;
        if let Some(feature) = &input.feature {
            let known = graph
                .get("features")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .any(|f| f.get("id").and_then(Value::as_str) == Some(feature.as_str()));
            if !known {
                return Err(ToolError::invalid(
                    "feature",
                    format!("part {part:?} has no feature {:?}", feature.as_str()),
                )
                .in_part(part));
            }
        }
        let near = match &input.near_mm {
            None => None,
            Some(point) => {
                let mut out = [0.0; 3];
                for (i, (slot, length)) in out.iter_mut().zip(point).enumerate() {
                    *slot = match &length.0 {
                        crate::types::Value::Number(n) => *n,
                        crate::types::Value::Expr(text) => values
                            .resolve(text, acw_core::Dimension::LENGTH)
                            .map_err(|e| {
                                ToolError::invalid(format!("near_mm[{i}]"), e.to_string())
                            })?,
                    };
                }
                Some(out)
            }
        };
        let mut request = match Self::request(state, part, &values) {
            Request::Made(build) => build.request.clone(),
            Request::Absent => {
                return Err(ToolError::invalid(
                    "part",
                    format!("there is no part {part:?}"),
                ));
            }
            Request::Refused(err) => return Err(err),
        };
        let mut what = json!({ "what": "faces" });
        if let Some(point) = near {
            what["near_mm"] = json!(point);
        }
        if let Some(fields) = request.as_object_mut() {
            fields.insert("measure".into(), what);
        }
        let listed = self
            .geometry
            .query(&request)
            .map_err(|err| rebuild_as_input(part, err))?;
        let aliases: Vec<(&str, &str)> = graph
            .get("aliases")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter_map(|(alias, name)| Some((alias.as_str(), name.as_str()?)))
            .collect();
        // An answer the core cannot read breaks the protocol, which the
        // tool layer reports as a crashed worker. Skipping the entry would
        // answer with a shorter list, which reads as "no such face".
        let broken = |what: String| {
            let mut err = ToolError::new(
                ErrorCode::WorkerCrashed,
                format!("the geometry worker's list of faces is unreadable: {what}"),
            );
            err.part = Some(part.to_string());
            err
        };
        let entries = listed
            .get("faces")
            .and_then(Value::as_array)
            .ok_or_else(|| broken("it has no `faces`".into()))?;
        let mut found: Vec<(f64, FoundFace)> = Vec::new();
        let mut of_a_file = false;
        for entry in entries {
            let face = Listed::read(entry)
                .ok_or_else(|| broken(format!("an entry lacks its name, kind or area: {entry}")))?;
            if near.is_some() && face.distance.is_none() {
                return Err(broken(format!(
                    "{} has no distance from near_mm",
                    face.name
                )));
            }
            if !face.matches(input) {
                continue;
            }
            of_a_file |= face.imported || drawing::is_curve(face.name);
            let mut names: Vec<String> = aliases
                .iter()
                .filter(|(_, name)| *name == face.name)
                .map(|(alias, _)| (*alias).to_string())
                .collect();
            names.sort();
            found.push((
                face.distance.unwrap_or(0.0),
                FoundFace {
                    name: face.name.to_string(),
                    aliases: Some(names),
                    surface: face.surface().to_string(),
                    area_mm2: face.area,
                    normal_unit: face.facing,
                },
            ));
        }
        if near.is_some() {
            let nearest = found.iter().map(|(d, _)| *d).fold(f64::INFINITY, f64::min);
            found.retain(|(d, _)| *d <= nearest + NEAR_TIE_MM);
        }
        let mut faces: Vec<FoundFace> = found.into_iter().map(|(_, f)| f).collect();
        // A scanned body or a logo has thousands of faces: the largest say
        // where it is.
        let left_out = if of_a_file {
            faces.len().saturating_sub(FILE_FACES)
        } else {
            0
        };
        if left_out > 0 {
            faces.sort_by(|a, b| b.area_mm2.total_cmp(&a.area_mm2));
            faces.truncate(FILE_FACES);
        }
        faces.sort_by(|a, b| a.name.cmp(&b.name));
        let mut outcome = Envelope::measured(&FoundFaces { faces });
        outcome.affected = vec![part.to_string()];
        if left_out > 0 {
            outcome
                .warnings
                .push(Warning::new("FACES_LEFT_OUT").in_part(part).saying(format!(
                    "these are the {FILE_FACES} largest faces; {left_out} smaller ones match \
                     too. Ask by surface, normal or near_mm for the one you need"
                )));
        }
        Ok(outcome)
    }

    /// Lets go of the result kept under `key`, so the next request for it
    /// rebuilds. The view uses it when the files a result names are gone
    /// from the project's cache.
    pub fn forget(&mut self, key: &str) {
        self.kept.remove(key);
        self.turns += 1;
    }

    /// The kept result under `key`, which counts as used now.
    fn kept(&mut self, key: &str) -> Option<Rebuilt> {
        let used = self.kept.get_mut(key)?;
        self.uses += 1;
        used.at = self.uses;
        Some(used.outcome.clone())
    }

    /// The rebuild's outcome, from the kept results when the same request
    /// was rebuilt before.
    fn rebuild(&mut self, build: &Build) -> Rebuilt {
        if let Some(outcome) = self.kept(build.key()) {
            return outcome;
        }
        let outcome = self.geometry.rebuild_part(&build.request).map(Arc::new);
        self.keep(build.key(), &outcome);
        outcome
    }

    /// Rebuilds those of `builds` that have no kept result, in their order,
    /// and gives what they came to. No other is begun once `go_on` says no
    /// to one of `builds`, by its place among them.
    fn rebuild_all(&mut self, builds: &[&Build], go_on: GoOn<'_>) -> Made {
        let mut waiting: Vec<(usize, &Build)> = Vec::new();
        for (at, build) in builds.iter().enumerate() {
            match self.kept(build.key()) {
                None => waiting.push((at, build)),
                Some(outcome) if go_on(at, outcome.as_ref().err()) => {}
                Some(_) => break,
            }
        }
        if waiting.is_empty() {
            return Made::new();
        }
        let requests: Vec<&Value> = waiting.iter().map(|(_, build)| &build.request).collect();
        let answers = self
            .geometry
            .rebuild_parts(&requests, &|at, err| go_on(waiting[at].0, err));
        let mut made = Made::new();
        for ((_, build), answer) in waiting.iter().zip(answers) {
            if let Some(answer) = answer {
                let outcome = answer.map(Arc::new);
                self.keep(build.key(), &outcome);
                made.insert(build.key().to_owned(), outcome);
            }
        }
        made
    }

    /// Keeps what a rebuild came to, unless it says nothing about the part,
    /// and lets go of the results used longest ago once there is no room.
    fn keep(&mut self, key: &str, outcome: &Rebuilt) {
        if !outcome.as_ref().err().is_none_or(lasting) {
            return;
        }
        while self.kept.len() >= self.room {
            let oldest = self.kept.iter().min_by_key(|(_, used)| used.at);
            let Some(oldest) = oldest.map(|(key, _)| key.clone()) else {
                break;
            };
            self.kept.remove(&oldest);
        }
        self.uses += 1;
        let used = Used {
            outcome: outcome.clone(),
            at: self.uses,
        };
        self.kept.insert(key.to_owned(), used);
        self.turns += 1;
    }
}

/// Where `part` of `state`, as `request` lays it and `rebuilt` measured it,
/// goes on the plate of `target`, which `name` names, and the worker's
/// `print` field for its 3MF (F-509).
fn on_plate(
    state: &ProjectState,
    part: &str,
    request: &Build,
    rebuilt: &Value,
    name: &str,
    target: &acw_print::Target,
) -> (export_slicer_3mf::Placement, Value) {
    let lying = acw_checks::orientation::Lying::of(rebuilt).ok();
    let placed = export_slicer_3mf::placement(target, lying.as_ref());
    let layout = export_slicer_3mf::layout(
        part,
        &display::of_part(state, part),
        request.version(),
        name,
        target,
        &placed,
        &request.lies(),
    );
    (placed, layout)
}

/// The names a feature made in a rebuild result, in the worker's order. A
/// suppressed feature is not in the result and made none.
fn names_of(result: &Value, feature: &str) -> Vec<String> {
    result
        .get("features")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|f| f.get("id").and_then(Value::as_str) == Some(feature))
        .and_then(|f| f.get("faces_made"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

/// Every name the features of a rebuild result made, in the worker's
/// order of features, each once.
pub(crate) fn all_names(result: &Value) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    result
        .get("features")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|f| f.get("faces_made").and_then(Value::as_array))
        .flatten()
        .filter_map(Value::as_str)
        .filter(|name| seen.insert(*name))
        .map(str::to_string)
        .collect()
}

/// A part's volume and box from a rebuild result: the volumes of its
/// bodies added up, and the box around them all. `None` when the result
/// holds no body, or a body without its measurements.
pub(crate) fn part_size(result: &Value) -> Option<(f64, Value)> {
    let bodies = result.get("bodies")?.as_object()?;
    let mut volume = 0.0;
    let mut corners: Option<([f64; 3], [f64; 3])> = None;
    for body in bodies.values() {
        volume += body.get("volume_mm3")?.as_f64()?;
        let bbox = body.get("bbox_mm")?;
        let (min, max) = (point(bbox.get("min")?)?, point(bbox.get("max")?)?);
        corners = Some(match corners {
            None => (min, max),
            Some((lo, hi)) => (
                std::array::from_fn(|i| lo[i].min(min[i])),
                std::array::from_fn(|i| hi[i].max(max[i])),
            ),
        });
    }
    let (min, max) = corners?;
    let size: [f64; 3] = std::array::from_fn(|i| max[i] - min[i]);
    Some((volume, json!({ "min": min, "max": max, "size": size })))
}

/// What a rebuild measured of the file that feature `id` brought in
/// (F-700): its box where it stands, its solids and its faces. None for
/// every other feature.
fn imported(result: &Value, id: &str) -> Option<Map<String, Value>> {
    let entry = result.get("standard_parts")?.get(id)?;
    if !is_imported(entry) {
        return None;
    }
    [
        ("bbox_mm", "bbox_mm"),
        ("solid_count", "solids"),
        ("face_count", "faces"),
    ]
    .into_iter()
    .map(|(measured, key)| Some((measured.to_string(), entry.get(key)?.clone())))
    .collect()
}

/// Whether an entry of a rebuild's `standard_parts` is a file the user
/// brought in, which stands among them (F-700).
pub fn is_imported(entry: &Value) -> bool {
    entry.get("imported").and_then(Value::as_bool) == Some(true)
}

/// Whether a rebuild placed standard parts (F-401), or a file the user
/// brought in (F-700).
fn has_standard_parts(result: &Value) -> bool {
    result
        .get("standard_parts")
        .and_then(Value::as_object)
        .is_some_and(|parts| !parts.is_empty())
}

pub(crate) fn point(value: &Value) -> Option<[f64; 3]> {
    match value.as_array()?.as_slice() {
        [x, y, z] => Some([x.as_f64()?, y.as_f64()?, z.as_f64()?]),
        _ => None,
    }
}

/// Whether a failure is the part's own: the kernel's verdict at a feature,
/// which every rebuild of the same request repeats. A worker that crashed
/// or ran out of time may do better on the next try, and a failure that
/// names no feature is the worker's, not the part's: a kernel that did not
/// load, or a bug in the worker.
pub(crate) fn lasting(err: &ToolError) -> bool {
    err.feature.is_some()
        && !matches!(
            err.code,
            ErrorCode::WorkerCrashed | ErrorCode::LimitExceeded
        )
}

/// How far a planar face may turn before its reference counts as moved
/// (radians): far above the noise of a kernel normal, far below any turn
/// a person makes.
pub const TURNED_RAD: f64 = 1e-6;

/// What one reference resolved to, from a rebuild's reference report.
struct Resolved<'a> {
    faces: u64,
    kind: &'a str,
    facing: Option<[f64; 3]>,
}

impl<'a> Resolved<'a> {
    /// The entry's fields, or None when one is missing or malformed: such an
    /// entry says nothing, so it is not compared.
    fn read(entry: &'a Value) -> Option<Self> {
        let facing = match entry.get("facing") {
            None => None,
            Some(v) => {
                let c: Option<Vec<f64>> = v.as_array()?.iter().map(Value::as_f64).collect();
                Some(<[f64; 3]>::try_from(c?).ok()?)
            }
        };
        Some(Self {
            faces: entry.get("faces")?.as_u64()?,
            kind: entry.get("kind")?.as_str()?,
            facing,
        })
    }
}

/// A reference in a rebuild's report: its feature and its face name.
type Key<'v> = (&'v str, &'v str);

fn references(result: &Value) -> Vec<(Key<'_>, &Value)> {
    result
        .get("references")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let feature = entry.get("feature")?.as_str()?;
            let reference = entry.get("reference")?.as_str()?;
            Some(((feature, reference), entry))
        })
        .collect()
}

/// The references of `now` that resolve otherwise than in `last`, as
/// `REF_MOVED` warnings of part `part` (Appendix B, 5.4). A reference
/// only one of the two reports has belongs to a feature the change added,
/// removed or rewrote, and is not compared.
fn moved(part: &str, last: &Value, now: &Value) -> Vec<Warning> {
    let before: BTreeMap<Key<'_>, &Value> = references(last).into_iter().collect();
    let mut warnings = Vec::new();
    for ((feature, reference), entry) in references(now) {
        let Some(old) = before.get(&(feature, reference)) else {
            continue;
        };
        let (Some(was), Some(is)) = (Resolved::read(old), Resolved::read(entry)) else {
            continue;
        };
        let mut changes = Vec::new();
        if was.faces != is.faces {
            changes.push(format!(
                "it resolved to {} before this change and to {} now",
                pieces(was.faces),
                pieces(is.faces)
            ));
        }
        if was.kind != is.kind {
            changes.push(format!("its kind changed from {} to {}", was.kind, is.kind));
        } else {
            match (was.facing, is.facing) {
                (Some(a), Some(b)) => {
                    let angle = turned(a, b);
                    if angle > TURNED_RAD {
                        changes.push(format!(
                            "it faced {} and faces {} now, turned by {} deg",
                            vector(a),
                            vector(b),
                            number(angle.to_degrees())
                        ));
                    }
                }
                (Some(_), None) => changes.push("its pieces no longer face one way".to_string()),
                (None, Some(_)) => changes.push("its pieces face one way now".to_string()),
                (None, None) => {}
            }
        }
        if !changes.is_empty() {
            warnings.push(
                Warning::new("REF_MOVED")
                    .in_part(part)
                    .at_feature(feature)
                    .at_reference(reference)
                    .saying(changes.join("; ")),
            );
        }
    }
    warnings
}

fn pieces(n: u64) -> String {
    if n == 1 {
        "1 face".to_string()
    } else {
        format!("{n} faces")
    }
}

/// The angle between two directions, in radians. `atan2` keeps small
/// angles exact where `acos` of a dot product near 1 would lose them.
fn turned(a: [f64; 3], b: [f64; 3]) -> f64 {
    let cross = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    let sine = cross.iter().map(|c| c * c).sum::<f64>().sqrt();
    let cosine: f64 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    sine.atan2(cosine)
}

fn vector(v: [f64; 3]) -> String {
    format!("({}, {}, {})", number(v[0]), number(v[1]), number(v[2]))
}

/// A number with at most four decimals and no trailing zeros.
fn number(x: f64) -> String {
    let text = format!("{x:.4}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".to_string()
    } else {
        text.to_string()
    }
}

/// How much farther than the nearest a face may lie from `find_faces`'s
/// `near_mm` and still count as nearest (mm): the precision values show
/// to (NF-21). A point on an edge finds both faces that meet there.
pub const NEAR_TIE_MM: f64 = 0.01;

/// How far a planar face's outward normal may lie from the axis that
/// `find_faces`'s `normal` names and still face that way (radians), as
/// Appendix A, 2.6 says: far above the noise of a kernel normal, far below
/// any turn a person makes. The same size as [`TURNED_RAD`], but a rule of
/// its own: a change to one leaves the other.
pub const FACING_RAD: f64 = 1e-6;

/// One face name as the worker lists it for `find_faces`: what its faces
/// are, together.
struct Listed<'v> {
    name: &'v str,
    /// The kind of every face that carries the name, or `mixed`.
    kind: &'v str,
    area: f64,
    /// The outward unit normal, when the faces are planar and face one way.
    facing: Option<[f64; 3]>,
    /// How far the faces lie from `near_mm`, when the call gave one.
    distance: Option<f64>,
    /// Whether they are a standard part's, which is a reference (F-401).
    standard: bool,
    /// Whether they are those of a file the user brought in, which is one
    /// too (F-700).
    imported: bool,
}

impl<'v> Listed<'v> {
    /// The entry's fields, or None when one is missing or malformed. Only
    /// `facing`, `distance_mm`, `standard_part` and `imported` may be
    /// absent.
    fn read(entry: &'v Value) -> Option<Self> {
        let facing = match entry.get("facing") {
            None => None,
            Some(v) => Some(point(v)?),
        };
        let distance = match entry.get("distance_mm") {
            None => None,
            Some(v) => Some(v.as_f64()?),
        };
        let flag = |key: &str| match entry.get(key) {
            None => Some(false),
            Some(v) => v.as_bool(),
        };
        Some(Self {
            name: entry.get("name")?.as_str()?,
            kind: entry.get("kind")?.as_str()?,
            area: entry.get("area_mm2")?.as_f64()?,
            facing,
            distance,
            standard: flag("standard_part")?,
            imported: flag("imported")?,
        })
    }

    /// The surface as `find_faces` names it: one of its five kinds, or
    /// `other` for every other kind and for faces of mixed kinds.
    fn surface(&self) -> &'static str {
        match self.kind {
            "plane" => "plane",
            "cylinder" => "cylinder",
            "cone" => "cone",
            "sphere" => "sphere",
            "torus" => "torus",
            _ => "other",
        }
    }

    /// Whether the name passes every filter the call gives. A standard
    /// part's and an imported file's faces are listed only to a call that
    /// names the feature that placed them: a screw's faces are no answer to
    /// a search for a face to drill or to round (F-401, F-700).
    fn matches(&self, input: &FindFacesInput) -> bool {
        if (self.standard || self.imported) && input.feature.is_none() {
            return false;
        }
        if let Some(feature) = &input.feature
            && feature_of(self.name) != feature.as_str()
        {
            return false;
        }
        if let Some(role) = &input.role
            && role_of(self.name) != Some(role.as_str())
        {
            return false;
        }
        if let Some(surface) = input.surface
            && serde_json::to_value(surface)
                .ok()
                .as_ref()
                .and_then(Value::as_str)
                != Some(self.surface())
        {
            return false;
        }
        if let Some(normal) = input.normal {
            let axis = normal_axis(normal);
            match self.facing {
                Some(facing) if turned(facing, axis) <= FACING_RAD => {}
                _ => return false,
            }
        }
        true
    }
}

fn normal_axis(normal: Normal) -> [f64; 3] {
    match normal {
        Normal::PlusX => [1.0, 0.0, 0.0],
        Normal::MinusX => [-1.0, 0.0, 0.0],
        Normal::PlusY => [0.0, 1.0, 0.0],
        Normal::MinusY => [0.0, -1.0, 0.0],
        Normal::PlusZ => [0.0, 0.0, 1.0],
        Normal::MinusZ => [0.0, 0.0, -1.0],
    }
}

/// The feature that made a face name: its first identifier. A pattern
/// copy `f[i]/<name>` and a hole `f[<id>].wall` belong to `f` (Appendix
/// B, 5.1).
pub fn feature_of(name: &str) -> &str {
    let end = name.find(['[', '.', '/']).unwrap_or(name.len());
    &name[..end]
}

/// A face name's role: what follows its last `.` outside brackets, without
/// any key, such as `wall`, `side` or `inner` (Appendix B, 5.1).
pub fn role_of(name: &str) -> Option<&str> {
    let mut depth = 0usize;
    let mut last = None;
    for (i, c) in name.char_indices() {
        match c {
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            '.' if depth == 0 => last = Some(i),
            _ => {}
        }
    }
    let role = &name[last? + 1..];
    Some(role.split('[').next().unwrap_or(role))
}

/// A failure of the part's own rebuild as `find_faces@1` reports it:
/// `INVALID_INPUT`, which its error list has, since the part's faces
/// cannot be listed. The worker's own failures, a crash or a time limit,
/// stay as they are.
fn rebuild_as_input(part: &str, err: ToolError) -> ToolError {
    match err.code {
        ErrorCode::WorkerCrashed | ErrorCode::LimitExceeded => return err,
        ErrorCode::InvalidInput if err.feature.is_none() => return err,
        _ => {}
    }
    let message = match &err.feature {
        Some(_) => format!(
            "{part} does not rebuild, so its faces cannot be listed: {}",
            err.message
        ),
        None => format!("the kernel could not list the faces: {}", err.message),
    };
    let mut out = ToolError::new(ErrorCode::InvalidInput, message);
    out.part = Some(part.to_string());
    out.feature = err.feature.clone();
    out.reference = err.reference.clone();
    out
}

/// A failure as `export@1` reports it, in the codes its error list has. A
/// part that does not rebuild is `INVALID_INPUT`, at its feature. When the
/// part rebuilt and only its file failed, such as a body that does not mesh
/// to a closed surface (AC-04), it is `CHECK_FAILED`. The worker's own
/// failures, a crash, a kernel that did not load or a time limit, stay as
/// they are.
fn export_error(part: &str, err: ToolError) -> ToolError {
    let mut out = err;
    out.part = Some(part.to_string());
    match out.code {
        ErrorCode::KernelFailed if out.feature.is_none() => out.code = ErrorCode::CheckFailed,
        ErrorCode::KernelFailed | ErrorCode::RefNotFound | ErrorCode::RefAmbiguous => {
            out.code = ErrorCode::InvalidInput;
            out.message = format!(
                "{part} does not rebuild, so it cannot be exported: {}",
                out.message
            );
        }
        _ => {}
    }
    out
}

/// A failure as `export@1` reports it for the outline of a face: the face
/// itself may be the one that is not there. Its reference has no feature.
fn outline_error(part: &str, err: ToolError) -> ToolError {
    if err.code == ErrorCode::RefNotFound && err.feature.is_none() {
        return err.in_part(part);
    }
    export_error(part, err)
}

fn no_part(part: &str) -> ToolError {
    ToolError::invalid("part", format!("there is no part {part:?}"))
}

/// A failure of the part's rebuild as `mass_properties@1` reports it, in
/// the codes its error list has: a part that does not rebuild is
/// `INVALID_INPUT`, at its feature. The worker's own failures, a crash or a
/// time limit, stay as they are.
fn weigh_error(part: &str, err: ToolError) -> ToolError {
    match err.code {
        ErrorCode::WorkerCrashed | ErrorCode::LimitExceeded => return err,
        ErrorCode::InvalidInput if err.feature.is_none() => return err.in_part(part),
        _ => {}
    }
    let message = match &err.feature {
        Some(_) => format!(
            "{part} does not rebuild, so it cannot be weighed: {}",
            err.message
        ),
        None => format!("the kernel could not rebuild {part}: {}", err.message),
    };
    let mut out = ToolError::new(ErrorCode::InvalidInput, message);
    out.part = Some(part.to_string());
    out.feature = err.feature.clone();
    out.reference = err.reference.clone();
    out
}

/// A kernel failure as `measure@1` reports it: `INVALID_INPUT`, which its
/// error list has. A failure at a feature means the part does not rebuild;
/// one without a feature is the measuring itself, such as a distance the
/// kernel could not find.
fn kernel_as_input(part: &str, err: ToolError) -> ToolError {
    if err.code != ErrorCode::KernelFailed {
        return err;
    }
    let message = match &err.feature {
        Some(_) => format!(
            "{part} does not rebuild, so it cannot be measured: {}",
            err.message
        ),
        None => format!("the kernel could not measure it: {}", err.message),
    };
    let mut out = ToolError::new(ErrorCode::InvalidInput, message);
    out.part = Some(part.to_string());
    out.feature = err.feature.clone();
    out.reference = err.reference.clone();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn report(entries: Value) -> Value {
        json!({ "references": entries })
    }

    #[test]
    fn a_face_name_gives_its_feature_and_role() {
        // The examples of Appendix B, 5.1.
        let names = [
            ("floor.end", "floor", Some("end")),
            ("floor.side[e_nose]", "floor", Some("side")),
            ("servo_inserts[front].wall", "servo_inserts", Some("wall")),
            ("vents[2]/vent[a].wall", "vents", Some("wall")),
            ("axles[1]/axle_boss.side[c]", "axles", Some("side")),
            ("rail_round.face[rail]", "rail_round", Some("face")),
            ("hollow.inner[floor.end]", "hollow", Some("inner")),
            (
                "hollow.inner[vents[2]/vent[a].wall]",
                "hollow",
                Some("inner"),
            ),
            ("top", "top", None),
        ];
        for (name, feature, role) in names {
            assert_eq!(feature_of(name), feature, "{name}");
            assert_eq!(role_of(name), role, "{name}");
        }
    }

    #[test]
    fn numbers_read_plainly() {
        assert_eq!(number(180.0), "180");
        assert_eq!(number(0.017_452_4), "0.0175");
        assert_eq!(number(-0.000_01), "0");
        assert_eq!(number(-1.0), "-1");
        assert_eq!(vector([0.0, -0.0, 1.0]), "(0, 0, 1)");
    }

    #[test]
    fn small_turns_are_measured_exactly() {
        let tiny = 1e-7_f64;
        let a = [0.0, 0.0, 1.0];
        let b = [0.0, tiny.sin(), tiny.cos()];
        assert!((turned(a, b) - tiny).abs() < 1e-15);
        assert!(turned(a, b) < TURNED_RAD);
        assert!((turned(a, [0.0, 0.0, -1.0]) - std::f64::consts::PI).abs() < 1e-15);
    }

    #[test]
    fn only_references_both_reports_hold_are_compared() {
        let last = report(json!([
            { "feature": "a", "reference": "p.end", "faces": 1, "kind": "plane", "facing": [0.0, 0.0, 1.0] },
            { "feature": "gone", "reference": "p.end", "faces": 1, "kind": "plane", "facing": [0.0, 0.0, 1.0] },
        ]));
        let now = report(json!([
            { "feature": "new", "reference": "p.end", "faces": 3, "kind": "plane" },
            { "feature": "a", "reference": "p.end", "faces": 2, "kind": "plane" },
        ]));
        let warnings = moved("p", &last, &now);
        assert_eq!(warnings.len(), 1);
        let w = &warnings[0];
        assert_eq!(
            (w.feature.as_deref(), w.reference.as_deref()),
            (Some("a"), Some("p.end"))
        );
        assert_eq!(
            w.message.as_deref(),
            Some(
                "it resolved to 1 face before this change and to 2 faces now; \
                 its pieces no longer face one way"
            )
        );
        // A rebuild without a report, as from a stand-in, has none to compare.
        assert!(moved("p", &Value::Null, &now).is_empty());
        assert!(moved("p", &last, &Value::Null).is_empty());
    }

    #[test]
    fn an_entry_that_says_too_little_is_not_compared() {
        let whole = json!({ "feature": "a", "reference": "p.end", "faces": 1, "kind": "plane",
                            "facing": [0.0, 0.0, 1.0] });
        let broken = [
            json!({ "feature": "a", "reference": "p.end", "kind": "plane" }),
            json!({ "feature": "a", "reference": "p.end", "faces": 1 }),
            json!({ "feature": "a", "reference": "p.end", "faces": "1", "kind": "plane" }),
            json!({ "feature": "a", "reference": "p.end", "faces": 1, "kind": "plane",
                    "facing": [0.0, null, 1.0] }),
            json!({ "feature": "a", "reference": "p.end", "faces": 1, "kind": "plane",
                    "facing": [0.0, 1.0] }),
            json!({ "feature": "a", "reference": "p.end", "faces": 1, "kind": "plane",
                    "facing": "up" }),
        ];
        for entry in broken {
            let other = report(json!([entry]));
            assert!(
                moved("p", &report(json!([whole])), &other).is_empty(),
                "{other}"
            );
            assert!(
                moved("p", &other, &report(json!([whole]))).is_empty(),
                "{other}"
            );
        }
    }

    fn golden(name: &str, part: &str) -> Value {
        let path = format!(
            "{}/../../golden/{name}/expected/{part}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let text = std::fs::read_to_string(&path).expect("the golden result");
        serde_json::from_str(&text).expect("JSON")
    }

    #[test]
    fn no_reference_of_the_golden_plate_moves_in_an_upstream_edit() {
        // The worker's own reports of `golden/references` (F-106): resized,
        // thicker, a new edge, another loop order, a split edge.
        let base = golden("references", "v0_base");
        assert_eq!(references(&base).len(), 7);
        for part in [
            "v1_resized",
            "v2_thicker",
            "v3_corner",
            "v4_loop",
            "v5_notch",
        ] {
            let now = golden("references", part);
            assert_eq!(references(&now).len(), 7, "{part}");
            assert!(moved("v", &base, &now).is_empty(), "{part}");
        }
    }

    #[test]
    fn a_groove_that_runs_through_splits_the_golden_top() {
        // The worker's own reports of `golden/split`: the groove that runs
        // out at the back splits the top the chamfer takes its edges from.
        let short = golden("split", "grooved");
        let through = golden("split", "grooved_through");
        let warnings = moved("grooved", &short, &through);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        let w = &warnings[0];
        assert_eq!(
            (w.feature.as_deref(), w.reference.as_deref()),
            (Some("edge"), Some("base.end"))
        );
        assert_eq!(
            w.message.as_deref(),
            Some("it resolved to 1 face before this change and to 2 faces now")
        );
        // Back again: the same reference, the other way round.
        assert_eq!(moved("grooved", &through, &short).len(), 1);
    }
}
