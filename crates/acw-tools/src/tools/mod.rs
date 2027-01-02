//! The tool catalogue of Appendix A: its full definitions, one module per
//! tool.
//!
//! The list below is the one place a tool is registered. It builds
//! [`Call`], the typed call an executor receives, and the registry's
//! entries.

pub mod accept_warning;
pub mod add_alignment_pin;
pub mod add_body_over;
pub mod add_boolean;
pub mod add_chamfer;
pub mod add_component;
pub mod add_dovetail;
pub mod add_drawing;
mod add_extrude;
pub mod add_fillet;
pub mod add_gear;
mod add_hole;
pub mod add_import;
pub mod add_joint;
pub mod add_loft;
pub mod add_mirror;
pub mod add_pattern;
pub mod add_pin;
pub mod add_ready_part;
pub mod add_revolve;
pub mod add_shell;
pub mod add_sketch;
pub mod add_snap_fit;
pub mod add_standard_part;
pub mod add_sweep;
pub mod add_text;
pub mod add_traced_body;
pub mod apply_calibration;
pub mod apply_interface;
pub mod arrange_plates;
pub mod ask_questions;
pub mod change_plates;
pub mod change_variant;
pub mod check_balance;
pub mod check_collisions;
pub mod check_printability;
pub mod correct_checks;
pub mod create_part;
pub mod delete_feature;
pub mod delete_parameter;
pub mod delete_part;
pub mod edit_sketch;
pub mod explain_value;
pub mod export;
pub mod export_plate;
pub mod export_shopping_list;
pub mod export_slicer_3mf;
pub mod export_test_piece;
pub mod find_components;
pub mod find_faces;
pub mod find_ready_parts;
pub mod gear_mesh;
pub mod get_fit;
mod get_model_summary;
pub mod get_shopping_list;
pub mod keep_reference;
pub mod make_parameter;
pub mod mass_properties;
pub mod measure;
pub mod measure_cut;
pub mod mirror_part;
pub mod nudge_part;
pub mod open_in_slicer;
pub mod open_variant;
pub mod open_version;
pub mod optimize_part;
pub mod place_part;
pub mod print_with_supports;
pub mod propose_decision;
pub mod propose_fit_correction;
pub mod propose_project_plan;
pub mod record_plate;
pub mod record_print;
pub mod record_test_piece;
pub mod rename_parameter;
pub mod report_failure;
pub mod report_fit;
pub mod score_orientations;
pub mod set_alias;
pub mod set_blueprint;
pub mod set_cable;
pub mod set_clearance;
pub mod set_decisions;
pub mod set_export_resolution;
pub mod set_feature;
pub mod set_interface;
pub mod set_layout_rule;
pub mod set_moving_joint;
pub mod set_name;
pub mod set_orientation;
mod set_parameter;
pub mod set_prices;
pub mod set_project_plan;
pub mod set_scale;
pub mod set_skeleton;
pub mod set_steering;
pub mod set_target;
pub mod split_joint;
pub mod split_part;
pub mod start_layout;
pub mod start_print;
pub mod start_variant;
pub mod submit_plan;
pub mod suggest_joints;
pub mod suggest_material;
pub mod trace_line;

pub use add_extrude::{AddExtrude, AddExtrudeInput, Direction};
pub use add_hole::{
    AddHole, AddHoleInput, Depth, HoleAt, HoleKind, HoleMeasure, HolePoint, MountItem, Size,
};
pub use get_model_summary::{Detail, GetModelSummary, GetModelSummaryInput, ModelSummary};
pub use set_parameter::{ParameterMeasure, ParameterUnit, SetParameter, SetParameterInput};

use crate::registry::{Entry, Problem, Tool};
use crate::types::Id;

/// The features a pattern or mirror copies: each once, and not the
/// feature itself, since a reference names only an earlier feature
/// (Appendix B, section 6).
pub(crate) fn distinct_features<'a>(
    own: &Id,
    features: impl Iterator<Item = &'a Id>,
) -> Result<(), Problem> {
    let mut seen = std::collections::BTreeSet::new();
    for (i, feature) in features.enumerate() {
        if feature == own {
            return Err(Problem::new(
                format!("features[{i}]"),
                format!("{:?} cannot copy itself", own.as_str()),
            ));
        }
        if !seen.insert(feature.as_str()) {
            return Err(Problem::new(
                format!("features[{i}]"),
                format!("{:?} is listed twice", feature.as_str()),
            ));
        }
    }
    Ok(())
}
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
    // Query
    GetModelSummary => GetModelSummary,
    Measure => measure::Measure,
    MeasureCut => measure_cut::MeasureCut,
    FindFaces => find_faces::FindFaces,
    ExplainValue => explain_value::ExplainValue,
    FindReadyParts => find_ready_parts::FindReadyParts,
    // Analysis
    MassProperties => mass_properties::MassProperties,
    CheckCollisions => check_collisions::CheckCollisions,
    CheckBalance => check_balance::CheckBalance,
    GetShoppingList => get_shopping_list::GetShoppingList,
    // Project and agent flow
    AskQuestions => ask_questions::AskQuestions,
    SubmitPlan => submit_plan::SubmitPlan,
    CorrectChecks => correct_checks::CorrectChecks,
    ProposeProjectPlan => propose_project_plan::ProposeProjectPlan,
    SetProjectPlan => set_project_plan::SetProjectPlan,
    ProposeDecision => propose_decision::ProposeDecision,
    SetDecisions => set_decisions::SetDecisions,
    SetScale => set_scale::SetScale,
    SetExportResolution => set_export_resolution::SetExportResolution,
    SetPrices => set_prices::SetPrices,
    StartLayout => start_layout::StartLayout,
    SetLayoutRule => set_layout_rule::SetLayoutRule,
    OpenVersion => open_version::OpenVersion,
    StartVariant => start_variant::StartVariant,
    OpenVariant => open_variant::OpenVariant,
    ChangeVariant => change_variant::ChangeVariant,
    CreatePart => create_part::CreatePart,
    SetTarget => set_target::SetTarget,
    ApplyCalibration => apply_calibration::ApplyCalibration,
    DeletePart => delete_part::DeletePart,
    RecordPrint => record_print::RecordPrint,
    ReportFit => report_fit::ReportFit,
    ArrangePlates => arrange_plates::ArrangePlates,
    ChangePlates => change_plates::ChangePlates,
    RecordPlate => record_plate::RecordPlate,
    RecordTestPiece => record_test_piece::RecordTestPiece,
    ReportFailure => report_failure::ReportFailure,
    // Modeling
    SetParameter => SetParameter,
    MakeParameter => make_parameter::MakeParameter,
    RenameParameter => rename_parameter::RenameParameter,
    DeleteParameter => delete_parameter::DeleteParameter,
    SetFeature => set_feature::SetFeature,
    AddSketch => add_sketch::AddSketch,
    EditSketch => edit_sketch::EditSketch,
    AddExtrude => AddExtrude,
    AddRevolve => add_revolve::AddRevolve,
    AddFillet => add_fillet::AddFillet,
    AddChamfer => add_chamfer::AddChamfer,
    AddShell => add_shell::AddShell,
    AddPattern => add_pattern::AddPattern,
    AddMirror => add_mirror::AddMirror,
    AddLoft => add_loft::AddLoft,
    AddBodyOver => add_body_over::AddBodyOver,
    AddDrawing => add_drawing::AddDrawing,
    TraceLine => trace_line::TraceLine,
    AddTracedBody => add_traced_body::AddTracedBody,
    AddSweep => add_sweep::AddSweep,
    AddBoolean => add_boolean::AddBoolean,
    AddText => add_text::AddText,
    AddReadyPart => add_ready_part::AddReadyPart,
    DeleteFeature => delete_feature::DeleteFeature,
    SetName => set_name::SetName,
    SetAlias => set_alias::SetAlias,
    SetSkeleton => set_skeleton::SetSkeleton,
    PlacePart => place_part::PlacePart,
    MirrorPart => mirror_part::MirrorPart,
    SetMovingJoint => set_moving_joint::SetMovingJoint,
    SetSteering => set_steering::SetSteering,
    SetInterface => set_interface::SetInterface,
    ApplyInterface => apply_interface::ApplyInterface,
    SetClearance => set_clearance::SetClearance,
    NudgePart => nudge_part::NudgePart,
    SetCable => set_cable::SetCable,
    // Manufacturing
    AddHole => AddHole,
    AddPin => add_pin::AddPin,
    AddDovetail => add_dovetail::AddDovetail,
    AddAlignmentPin => add_alignment_pin::AddAlignmentPin,
    AddSnapFit => add_snap_fit::AddSnapFit,
    AddGear => add_gear::AddGear,
    GearMesh => gear_mesh::GearMesh,
    SuggestJoints => suggest_joints::SuggestJoints,
    AddJoint => add_joint::AddJoint,
    GetFit => get_fit::GetFit,
    SuggestMaterial => suggest_material::SuggestMaterial,
    ProposeFitCorrection => propose_fit_correction::ProposeFitCorrection,
    CheckPrintability => check_printability::CheckPrintability,
    ScoreOrientations => score_orientations::ScoreOrientations,
    SetOrientation => set_orientation::SetOrientation,
    OptimizePart => optimize_part::OptimizePart,
    SplitPart => split_part::SplitPart,
    AcceptWarning => accept_warning::AcceptWarning,
    PrintWithSupports => print_with_supports::PrintWithSupports,
    // Component
    AddStandardPart => add_standard_part::AddStandardPart,
    FindComponents => find_components::FindComponents,
    AddComponent => add_component::AddComponent,
    KeepReference => keep_reference::KeepReference,
    AddImport => add_import::AddImport,
    SetBlueprint => set_blueprint::SetBlueprint,
    // Export
    Export => export::Export,
    ExportSlicer3mf => export_slicer_3mf::ExportSlicer3mf,
    OpenInSlicer => open_in_slicer::OpenInSlicer,
    StartPrint => start_print::StartPrint,
    ExportPlate => export_plate::ExportPlate,
    ExportTestPiece => export_test_piece::ExportTestPiece,
    ExportShoppingList => export_shopping_list::ExportShoppingList,
}
