//! Going back to a kept version, and the variants of a project (F-114,
//! F-209; architecture, "Versions and variants").
//!
//! A tool opens no file (`.claude/rules/rust.md`). The app gives the command
//! path the project's kept versions
//! ([`CommandPath::with_versions`](crate::CommandPath::with_versions)), and
//! keeps the design that is open before a call here takes its place. Each
//! tool only proposes a change of the model, so it is one step of the undo
//! history like any other.

use acw_core::{ChangeSet, ProjectState, Variant, Variants};
use acw_rules::edit::id_words;

use crate::envelope::Outcome;
use crate::error::ToolError;
use crate::tools::change_variant::{ChangeVariantInput, ChangedVariant};
use crate::tools::open_variant::{OpenVariantInput, OpenedVariant};
use crate::tools::open_version::{OpenVersionInput, OpenedVersion};
use crate::tools::start_variant::{StartVariantInput, StartedVariant};

/// What the design the project began with is called, in the window and in a
/// file by hand. No variant takes the name.
const ORIGINAL: &str = "original";

/// The most characters of a variant's id that come from its name.
const MAX_ID_WORDS_LEN: usize = 48;

/// The kept versions of the open project.
pub trait Versions {
    /// The design the version `id` holds, as a change to a project without
    /// anything, or why it cannot be read: in English and without a path of
    /// the user's (NF-13).
    fn design(&self, id: &str) -> Result<ChangeSet, String>;

    /// The newest version that holds the design of `model`.
    fn holding(&self, model: &ProjectState) -> Option<String>;
}

/// No kept versions: every one asked for is not there.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoVersions;

impl Versions for NoVersions {
    fn design(&self, _: &str) -> Result<ChangeSet, String> {
        Err("the version is not there".into())
    }

    fn holding(&self, _: &ProjectState) -> Option<String> {
        None
    }
}

/// `open_version@1`: the open variant stays the open one.
pub(crate) fn open(
    input: &OpenVersionInput,
    model: &ProjectState,
    versions: &dyn Versions,
) -> Result<Outcome, ToolError> {
    let after = with_design(model, "version", &input.version, versions)?;
    let measure = OpenedVersion {
        version: input.version.clone(),
    };
    Ok(brought(model, &after, Outcome::measured(&measure)))
}

/// `start_variant@1`.
pub(crate) fn start(
    input: &StartVariantInput,
    model: &ProjectState,
    versions: &dyn Versions,
) -> Result<Outcome, ToolError> {
    let name = input.name.as_str();
    let mut variants = model.variants().clone();
    free("name", name, &variants, None)?;
    let kept = kept(model, versions)?;
    let from = input.from.clone().unwrap_or_else(|| kept.clone());
    let mut after = match &input.from {
        Some(from) => with_design(model, "from", from, versions)?,
        None => model.clone(),
    };
    let id = new_id(name, &variants);
    let variant = Variant {
        name: name.to_string(),
        from: from.clone(),
        // `opened` takes it out again: until then it is not the open one.
        holds: Some(from.clone()),
    };
    variants.variants.insert(id.clone(), variant);
    let variants = variants.opened(Some(&id), &kept);
    set_variants(&mut after, variants, "name")?;
    let measure = StartedVariant {
        variant: id,
        from,
        kept,
    };
    Ok(brought(model, &after, Outcome::measured(&measure)))
}

/// `open_variant@1`.
pub(crate) fn change_over(
    input: &OpenVariantInput,
    model: &ProjectState,
    versions: &dyn Versions,
) -> Result<Outcome, ToolError> {
    let to = input.variant.as_ref().map(crate::types::Id::as_str);
    let variants = model.variants();
    let invalid = |message: &str| ToolError::invalid("variant", message);
    if to == variants.open.as_deref() {
        return Err(invalid("it is open already"));
    }
    let version = variants
        .held(to)
        .ok_or_else(|| invalid("the project has no such variant"))?;
    let kept = kept(model, versions)?;
    let mut after = with_design(model, "variant", version, versions)?;
    let measure = OpenedVariant {
        variant: to.map(String::from),
        version: version.to_string(),
        kept: kept.clone(),
    };
    set_variants(&mut after, variants.clone().opened(to, &kept), "variant")?;
    Ok(brought(model, &after, Outcome::measured(&measure)))
}

/// `change_variant@1`.
pub(crate) fn change(
    input: &ChangeVariantInput,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let id = input.variant.as_str();
    let mut variants = model.variants().clone();
    let invalid = |message: &str| ToolError::invalid("variant", message);
    let Some(variant) = variants.variants.get_mut(id) else {
        return Err(invalid("the project has no such variant"));
    };
    let was = variant.name.clone();
    match &input.name {
        Some(name) => {
            variant.name = name.as_str().to_string();
            free("name", name.as_str(), &variants, Some(id))?;
        }
        None if variants.open.as_deref() == Some(id) => {
            return Err(invalid("it is open: open another one first"));
        }
        None => {
            variants.variants.remove(id);
        }
    }
    let mut after = model.clone();
    set_variants(&mut after, variants, "name")?;
    let measure = ChangedVariant {
        name: input.name.as_ref().map(|name| name.as_str().to_string()),
        was,
    };
    let mut outcome = Outcome::measured(&measure);
    outcome.change = serde_json::to_value(model.diff(&after)).ok();
    Ok(outcome)
}

/// The version that holds the design that is open: a call here takes its
/// place, and nothing is lost that no version has (F-209).
fn kept(model: &ProjectState, versions: &dyn Versions) -> Result<String, ToolError> {
    versions.holding(model).ok_or_else(|| {
        ToolError::denied("no version holds the project as it is, so it cannot be left")
    })
}

/// `model` with the design of `version`, which the input names at `field`.
fn with_design(
    model: &ProjectState,
    field: &str,
    version: &str,
    versions: &dyn Versions,
) -> Result<ProjectState, ToolError> {
    let design = versions
        .design(version)
        .map_err(|reason| ToolError::invalid(field, reason))?;
    model
        .with_design(&design)
        .map_err(|err| ToolError::invalid(field, err.to_string()))
}

/// The step from `model` to `after`, whose parts come back as they were kept.
fn brought(model: &ProjectState, after: &ProjectState, mut outcome: Outcome) -> Outcome {
    let change = model.diff(after);
    outcome.affected = change.parts.keys().cloned().collect();
    outcome.change = serde_json::to_value(change).ok();
    outcome.as_kept = true;
    outcome
}

fn set_variants(
    state: &mut ProjectState,
    variants: Variants,
    field: &str,
) -> Result<(), ToolError> {
    state
        .apply(&ChangeSet::default().set_variants(variants))
        .map(drop)
        .map_err(|err| ToolError::invalid(field, err.to_string()))
}

/// Refuses a name another variant than `but` has, or the original.
fn free(field: &str, name: &str, variants: &Variants, but: Option<&str>) -> Result<(), ToolError> {
    if acw_core::display::folded(name) == ORIGINAL || variants.named(name, but).is_some() {
        return Err(ToolError::invalid(field, "another variant is called that"));
    }
    Ok(())
}

/// A new variant's id: the words of its name.
fn new_id(name: &str, variants: &Variants) -> String {
    let mut words = id_words(name, '_');
    // Every character is ASCII, so any length is a boundary.
    words.truncate(MAX_ID_WORDS_LEN);
    let words = words.trim_end_matches('_');
    let base = if words.starts_with(|c: char| c.is_ascii_lowercase()) {
        words.to_string()
    } else {
        format!("variant_{words}").trim_end_matches('_').to_string()
    };
    std::iter::once(base.clone())
        .chain((2u32..).map(|n| format!("{base}_{n}")))
        .find(|id| !variants.variants.contains_key(id))
        .unwrap_or(base)
}
