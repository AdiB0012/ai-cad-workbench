//! The agent evaluation suite from the command line (spec section 10,
//! "Agent evaluation suite"; docs/architecture.md, "Evaluation"; ACW-74).
//!
//! The runner itself is the app's ([`acw_app::evaluation`]), which also
//! runs it from the window (F-312). This crate gives it what only the
//! command line has:
//!
//! - [`setup`]: the model, its key from the environment, and the folders.
//! - [`models`]: which model a run evaluates, and the reference solutions
//!   that play one.
//! - [`estimate`]: what a run costs on each Claude model, as a report.

pub mod estimate;
pub mod models;
pub mod setup;

pub use acw_app::evaluation::{Error, harness, hidden, report, runner, task};
