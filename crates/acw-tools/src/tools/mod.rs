//! The tool catalogue of Appendix A, one module per tool.
//!
//! The list below is the one place a tool is registered. It builds
//! [`Call`], the typed call an executor receives, and the registry's
//! entries.

mod add_extrude;
mod add_hole;
mod get_model_summary;
mod set_parameter;

pub use add_extrude::{AddExtrude, AddExtrudeInput, Direction};
pub use add_hole::{AddHole, AddHoleInput, Depth, HoleAt, HoleKind, HoleMeasure, HolePoint};
pub use get_model_summary::{Detail, GetModelSummary, GetModelSummaryInput, ModelSummary};
pub use set_parameter::{ParameterMeasure, ParameterUnit, SetParameter, SetParameterInput};

use crate::registry::{Entry, Tool};
use crate::spec::ToolSpec;

macro_rules! catalogue {
    ($($variant:ident => $tool:ty),* $(,)?) => {
        /// A checked call to one tool, with its typed input. Executors match
        /// on it, so a new tool cannot be left without an executor.
        #[derive(Debug, Clone, PartialEq)]
        pub enum Call {
            $($variant(<$tool as Tool>::Input)),*
        }

        impl Call {
            pub fn spec(&self) -> &'static ToolSpec {
                match self {
                    $(Self::$variant(_) => &<$tool as Tool>::SPEC),*
                }
            }

            /// The input as the action log stores it: checked, with
            /// sorted keys (NF-09).
            pub fn input(&self) -> serde_json::Value {
                let value = match self {
                    $(Self::$variant(input) => serde_json::to_value(input)),*
                };
                // A typed input always serialises: every field is a string,
                // number, list or map with string keys.
                value.unwrap_or_default()
            }
        }

        pub(crate) fn entries() -> Vec<Entry> {
            vec![$(Entry::of::<$tool>(Call::$variant)),*]
        }
    };
}

catalogue! {
    GetModelSummary => GetModelSummary,
    SetParameter => SetParameter,
    AddExtrude => AddExtrude,
    AddHole => AddHole,
}
