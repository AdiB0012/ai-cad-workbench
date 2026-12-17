//! Worker processes for the Rust core (architecture, "Runtime processes"
//! and "Worker API").
//!
//! Heavy or risky work runs in its own process: the geometry worker in R1,
//! a pool of them and the analysis worker and script sandbox later. The
//! core talks to every worker the same way, JSON-RPC 2.0 over its standard
//! input and output with a length prefix on each message ([`frame`]), so a
//! Rust geometry worker can replace the Python one without a change to the
//! core, the tools or the project format.
//!
//! The [`Supervisor`] starts workers on first use, keeps them warm with a
//! heartbeat, puts a time limit on every call, kills a worker to cancel a
//! call, and restarts a dead worker with back-off. A worker keeps no model
//! between calls (AD-15), so a restart loses nothing (NF-08).

pub mod error;
pub mod frame;
pub mod rpc;
pub mod supervisor;

pub use error::WorkerError;
pub use supervisor::{Supervisor, WorkerSpec, WorkerStatus};
