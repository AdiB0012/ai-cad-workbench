//! The tool registry (F-201, F-902): every change to a model goes through
//! it, from the agent, a hand edit, a script or an MCP client alike.
//!
//! A tool is defined once, in Rust ([`Tool`]): its metadata ([`ToolSpec`]),
//! its typed input and its typed measurements. The registry reads a call's
//! input into the typed input, so an invalid input never reaches an
//! executor. It gates the call by actor and phase ([`policy`]), and wraps
//! the result in the one envelope ([`Envelope`]). The JSON Schemas and the
//! catalogue in `schemas/` are generated from the same definitions
//! ([`catalogue`], NF-24).
//!
//! The architecture's contract is in `docs/architecture.md`, "Tool layer
//! contract"; the catalogue is Appendix A (`docs/appendix-a-tools.md`).

pub mod acceptance;
pub mod add;
mod advice;
pub mod alias;
mod along;
mod apart;
pub mod assembly;
mod balance;
mod body;
mod body_over;
pub mod calibration;
pub mod catalogue;
pub mod collisions;
pub mod command;
pub mod component;
pub mod core_executor;
pub mod decisions;
pub mod delete;
pub mod drawing;
pub mod edit;
pub mod envelope;
pub mod error;
pub mod explain;
pub mod filament;
pub mod fit_feedback;
mod gears;
pub mod geometry;
pub mod interfaces;
pub mod joints;
pub mod kept;
pub mod layout;
pub mod layouts;
pub mod log;
pub mod mass;
pub mod mirrored;
pub mod motion;
mod mounting;
mod moves;
pub mod naming;
mod numbers;
pub mod on_model;
pub mod on_the_way;
pub mod optimize;
pub mod orientation;
pub mod parameter;
pub mod plates;
pub mod policy;
pub mod print_failure;
pub mod print_fixes;
pub mod print_record;
pub mod print_sender;
pub mod project_plan;
pub mod ready;
pub mod recovery;
pub mod references;
pub mod registry;
pub mod resolution;
pub mod scale;
pub mod shopping;
pub mod sketch;
pub mod slicer;
pub mod slots;
pub mod spaces;
pub mod spec;
pub mod split;
pub mod steering;
pub mod story;
pub mod swap;
pub mod target;
pub mod test_piece;
pub mod ties;
pub mod timeline;
pub mod tools;
pub mod traced;
mod traced_body;
pub mod types;
pub mod verify;
pub mod versions;

pub use command::{CommandPath, Diverged, ReplayPolicy, Request, Sinks, Stage};
pub use core_executor::CoreExecutor;
pub use envelope::{Envelope, FeatureAt, Moved, Outcome, Warning};
pub use error::{ErrorCode, ToolError};
pub use geometry::{Gate, Geometry, Jointed, NoWorker, Placed, Shown, Unchecked, links, poses};
pub use log::{ActionLog, Event, FileActionLog, MemoryLog};
pub use policy::{Actor, Context, Phase};
pub use print_failure::FailureSearch;
pub use print_fixes::{FindingSearch, fixable};
pub use print_sender::{NoSender, PrintSender};
pub use recovery::{ChangeFate, Fix, FixAction, FixCall, Place, Search, Side, Size};
pub use registry::{Checked, Confirmation, Executor, Registry, Tool};
pub use slicer::{NoSlicer, SlicerOpener};
pub use spec::ToolSpec;
pub use story::{Asked, By, NoStory, SetBy, Story, Trace};
pub use target::{LibraryExecutor, SharedCatalog};
pub use timeline::{Past, Timeline};
pub use tools::Call;
pub use versions::{NoVersions, Versions};
