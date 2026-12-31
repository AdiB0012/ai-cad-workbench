//! Project files on disk (F-100, NF-22).
//!
//! A project is a folder of text files that works with git (spec section 5):
//!
//! ```text
//! project.toml    name, units, scale, export resolution, default target, schema version
//! params.toml     named parameters and their expressions
//! targets.lock    the fit table, material and printer profile the project builds with
//! components.lock the spec of each bought component the project uses, once it has one
//! references.lock the source and license of each file it brought in, once there is one
//! skeleton.json   shared planes, axes and points, once the project has one
//! interfaces.json what two parts share where they meet, once some do
//! assembly.json   where each part stands and what moves, once one is placed
//! blueprints.json the images laid on a plane at true scale, once there is one
//! plan.json       the project plan, once the project has one
//! layout.json     the slots and rules of the layout it started from, if any
//! decisions.json  what the user decided for the whole project, once they did
//! prices.json     what the things on the shopping list cost, once one has a price
//! plates.json     which part lies where on which build plate, once some do
//! variants.json   the project's variants and which one is open, once it has one
//! parts/          one <part>.feat.json per part, and its generated <part>.py
//! intent.jsonl    design intent, one record per line
//! prints.jsonl    print records and fit feedback, one per line
//! versions/       the kept versions, one file each, once there is one
//! references/     the STEP and STL files and images it brought in, named by their hash
//! checks/         latest check results
//! logs/agent/     tool-call log per session, and the conversations in chats/
//! exports/        STEP, STL, 3MF, the shopping list
//! .acw/           journal, project lock, runs that wait for the user; not versioned
//! .cache/         meshes, solids and renders; safe to delete; not versioned
//! ```
//!
//! Every file is written in a stable key order and pretty-printed, so a git
//! diff shows only what changed. Every save writes a temporary file and
//! renames it over the old one, so a crash cannot leave half a file. Every
//! file carries `schema_version`; [`migrate`] brings older files forward.
//!
//! An open project is a [`Session`]: it holds the project lock, writes
//! every transaction to the journal in `.acw/journal/` before it is
//! applied, autosaves, and after a crash offers the edits the files do not
//! hold yet (F-115, NF-08, NF-10).
//!
//! This crate reads and writes the files. What the values mean, such as
//! whether a parameter's expression is valid, is checked in `acw-core`.
//!
//! The [`library`] is the app's own SQLite database, apart from any
//! project: the materials the user edited or added, the calibrated fit
//! tables, the cost ledger (F-305), the projects opened last (ACW-96), how
//! good each model was at the evaluation tasks (F-312), and later the other
//! catalogues of the architecture's "Library database".
//!
//! The files a project brings in lie in [`references`] (F-700), and the
//! versions the user keeps in [`versions`] (F-114).
//!
//! The assistant's conversations are files of a project too ([`chats`],
//! D-11). What a line of one means is `acw-agent`'s business. What a run in
//! one of them has built waits in [`runs`] until the user decides (F-215).
//!
//! The [`logs`] are files in the app's own log folder: they have a size
//! limit, and a mark there tells a run of the app that crashed (F-121).

pub mod chats;
pub mod error;
pub mod files;
pub mod layout;
pub mod library;
mod lock;
pub mod logs;
pub mod migrate;
pub mod project;
pub mod references;
pub mod runs;
pub mod session;
pub mod versions;
pub mod waiting;

pub use chats::{ChatFile, Listed};
pub use error::Error;
pub use library::benchmarks::BenchmarkRow;
pub use library::ledger::{LedgerRow, LedgerTotal};
pub use library::recent::RecentRow;
pub use library::{CalibrationRow, ComponentRow, Library, MaterialRow, PrinterRow};
pub use logs::{RunMark, SizedLog};
pub use project::{Assembly, Manifest, Params, Project};
pub use session::{AutosaveClock, FileJournal, Opened, Opening, Recovery, Session};
