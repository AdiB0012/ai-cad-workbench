//! `export_shopping_list@1`: the shopping list as CSV or XLSX (F-706).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::shopping::file::SheetFormat;
use crate::shopping::words::Language;
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportShoppingListInput {
    pub format: SheetFormat,
    /// The language of its words, and in a CSV of its numbers.
    pub language: Language,
}

impl Validate for ExportShoppingListInput {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportedList {
    /// The file, from the project folder.
    pub file: String,
    pub bytes: u64,
    /// The parts to print and the things to buy in it.
    pub row_count: usize,
}

pub struct ExportShoppingList;

impl Tool for ExportShoppingList {
    const SPEC: ToolSpec = ToolSpec {
        name: "export_shopping_list",
        version: 1,
        group: Group::Export,
        effect: Effect::Io,
        // The assistant reads the list with `get_shopping_list`; the file is
        // the user's click in the window.
        risk: Risk::NeverAi,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "Writes the shopping list as CSV or XLSX to exports/, never over a file that differs (F-706, F-209).",
        requirements: &["F-706", "F-409"],
        errors: &[ErrorCode::InvalidInput, ErrorCode::KernelFailed],
    };
    type Input = ExportShoppingListInput;
    type Measure = ExportedList;

    fn example() -> Example {
        Example {
            input: json!({ "format": "xlsx", "language": "en" }),
            measure: json!({
                "file": "exports/shopping-list.xlsx",
                "bytes": 7212,
                "row_count": 9
            }),
            warnings: vec![],
        }
    }
}
