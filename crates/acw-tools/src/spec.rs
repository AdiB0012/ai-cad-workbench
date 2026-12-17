//! What a tool is, as data (architecture, "Tool layer contract", "Tool
//! definition").

use serde::Serialize;

use crate::error::ErrorCode;

/// The group a tool belongs to (F-202).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Modeling,
    Query,
    Component,
    Manufacturing,
    Analysis,
    Export,
    Project,
}

/// What a call does to the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    /// No change.
    Read,
    /// Returns a change set for the transaction manager to commit.
    Propose,
    /// Export, slicer or printer: acts outside the model.
    Io,
}

/// Who may call a tool, and whether it waits for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    Safe,
    /// Delete, overwrite or leave the project: waits for the user's click
    /// (F-209).
    Confirm,
    /// In no model's tool list; only the user calls it (F-810).
    NeverAi,
}

/// Where a tool's work runs: the architecture's `executor` field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Runs {
    /// Project state in `acw-core`.
    Core,
    /// Fit, material and mechanism numbers in `acw-rules` (AD-04).
    Rules,
    /// The geometry worker, over JSON-RPC (AD-03).
    Worker,
    /// The analysis worker.
    Analysis,
    /// An outside program, such as a slicer.
    Program,
}

/// A tool's definition. Every field but the input and result types, which
/// come from the [`Tool`](crate::Tool) that carries this spec.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ToolSpec {
    pub name: &'static str,
    /// A released version never changes; a change is a new version.
    pub version: u32,
    pub group: Group,
    pub effect: Effect,
    pub risk: Risk,
    /// Where the work runs, in the order it runs.
    pub executor: &'static [Runs],
    /// The tool takes a kind and a size, never a fit-critical number, and
    /// reports where its numbers came from (spec section 4.5).
    pub fit_critical: bool,
    /// One or two sentences for the model and the generated documentation.
    pub summary: &'static str,
    pub requirements: &'static [&'static str],
    /// The failure codes the tool can return.
    pub errors: &'static [ErrorCode],
}

impl ToolSpec {
    /// The stable id in the action log, MCP and the evaluation suite, such
    /// as `add_hole@1`.
    pub fn id(&self) -> String {
        format!("{}@{}", self.name, self.version)
    }
}
