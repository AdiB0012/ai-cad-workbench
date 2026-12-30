//! Project state for the AI CAD Workbench core.
//!
//! This first part holds named parameters with units and expressions
//! (F-102). Lengths are millimetres and angles degrees, in double precision,
//! shown to 0.01 (NF-21). An expression whose units do not match is refused
//! (architecture, "Feature graph"), and the core resolves every expression to
//! a number before anything reaches a worker.
//!
//! - [`units`]: dimensions, units and quantities.
//! - [`expr`]: the expression language: parse, evaluate, list the names used.
//! - [`linear`]: the difference of two expressions, without what cancels out.
//! - [`params`]: a project's parameter set, evaluated in dependency order, and
//!   the index of which features a parameter change rebuilds.
//! - [`graph`]: a part's feature graph as the file holds it (Appendix B).
//! - [`shape`]: a sketch's rectangles, slots and polygons as lines and arcs.
//! - [`sketch_frame`]: where a sketch on a base plane lies, also a tilted one.
//! - [`spline`]: the smooth curve through a sketch's given points (F-101).
//! - [`names`]: face names (Appendix B, section 5.1).
//! - [`display`]: what a part or a feature is called, beside its id (D-03).
//! - [`rebuild`]: the `rebuild_part` request, with every quantity resolved.
//! - [`resized`]: the sizes a change alters, and the faces each acts at
//!   (F-109, F-205).
//! - [`gist`]: what a feature is in one line, and the bought parts a project
//!   holds (F-107, F-401).
//! - [`shopping`]: what the project needs, counted from its parts (F-706).
//! - [`plates`]: which part lies where on which build plate (F-511).
//! - [`prices`]: what the things on that list cost, typed in by hand (F-409).
//! - [`fits`]: the fit table a part's holes by kind take their numbers
//!   from, and what each hole took (F-503).
//! - [`explain`]: why each of those numbers is what it is (F-208).
//! - [`standard`]: standard parts, from a size's name to finished numbers
//!   (F-401).
//! - [`skeleton`]: the project's named planes, axes, points and spaces
//!   (F-117).
//! - [`assembly`]: placed parts, and where each one stands (F-111).
//! - [`motion`]: the joints that move, and where the parts stand once they
//!   are moved (F-111).
//! - [`linkage`]: joints that close a loop, solved together (F-111).
//! - [`interface`]: what two parts share where they meet (F-118).
//! - [`layout`]: the slots and the rules of the layout a project started
//!   from (F-413).
//! - [`reference`]: the files a project refers to, with their source and
//!   license (F-700, F-709).
//! - [`resolution`]: how closely an export's triangles follow the surfaces
//!   (F-702).
//! - [`blueprint`]: images laid on a plane at true scale (F-704, F-103).
//! - [`component`]: a bought component in a part, by its spec (F-407).
//! - [`cables`]: which components are connected by a cable (F-406).
//! - [`carried`]: a bought component that stands in the project by itself,
//!   to build around (F-404).
//! - [`mirrored`]: a part that is the mirror image of another one and follows
//!   it.
//! - [`pieces`]: a part that is printed in pieces, and the parts that are
//!   its pieces (F-803).
//! - [`state`]: the project state in memory, and change sets with exact
//!   inverses.
//! - [`prints`]: print records, and whether a part is printed in its
//!   version (F-903).
//! - [`test_piece`]: which holes, seats and joints a test piece tries, and
//!   what goes into them (F-513).
//! - [`lifecycle`]: each part's lifecycle status, derived from its version,
//!   its checks and its prints (F-900).
//! - [`project_plan`]: the plan of a whole build, where its entries stand
//!   and what comes next (F-901).
//! - [`decisions`]: what the user decided for the whole project (F-212).
//! - `memo`: what is worked out from the state and kept beside it (NF-03).
//! - [`variants`]: other ideas for the same project, and what a kept version
//!   holds of it (F-114).
//! - [`transaction`]: the one writer: the staged workspace, commits, and
//!   undo and redo (F-105).

pub mod assembly;
pub mod blueprint;
pub mod cables;
pub mod carried;
pub mod component;
pub mod decisions;
pub mod display;
pub mod drawing;
pub mod error;
pub mod explain;
pub mod expr;
pub mod fits;
pub mod gist;
pub mod graph;
pub mod interface;
pub mod layout;
pub mod lifecycle;
pub mod linear;
pub mod linkage;
mod memo;
pub mod mirrored;
pub mod motion;
pub mod names;
pub mod params;
pub mod pieces;
pub mod plates;
pub mod prices;
pub mod prints;
pub mod project_plan;
pub mod rebuild;
pub mod reference;
pub mod resized;
pub mod resolution;
pub mod shape;
pub mod shopping;
pub mod skeleton;
pub mod sketch_frame;
pub mod spline;
pub mod standard;
pub mod state;
pub mod test_piece;
pub mod transaction;
pub mod units;
pub mod variants;
pub mod why;

pub use assembly::{Placement, Pose};
pub use blueprint::Blueprint;
pub use cables::Cable;
pub use decisions::Decision;
pub use error::Error;
pub use expr::Expr;
pub use interface::Interface;
pub use layout::Layout;
pub use mirrored::Mirrored;
pub use motion::MovingJoint;
pub use params::{Evaluation, FeatureUses, ParameterSet};
pub use plates::{BuildPlate, Piece, PieceId, Plates};
pub use prices::{Price, Prices};
pub use prints::{Failure, FeatureFit, FitReport, PrintRecord, PrintResult};
pub use project_plan::ProjectPlan;
pub use reference::ReferenceFile;
pub use resolution::Resolution;
pub use skeleton::{Element, Frame};
pub use state::{Author, ChangeSet, Intent, ProjectState};
pub use transaction::{Journal, JournalEntry, Source, Transactions};
pub use units::{Dimension, Quantity};
pub use variants::{Variant, Variants};
pub use why::Why;
