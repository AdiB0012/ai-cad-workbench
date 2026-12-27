//! The kept versions and the variants of the open project, for the Versions
//! tab (F-114, F-209; architecture, "Versions and variants").
//!
//! A version is a file beside the model, so keeping, naming and deleting one
//! is no step of the undo history. Going back to one, and changing over
//! between variants, are tools like any other edit. What such a call leaves
//! is kept first, in a version of its own, so nothing is lost that nobody
//! asked about.
//!
//! What is printed is kept by itself: before a print is recorded, the design
//! is, and the version then notes the record.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use acw_core::prints::PrintRecord;
use acw_core::{ChangeSet, ProjectState, Transactions, Variants, display};
use acw_store::versions::{self, About, InVariant, Reason, Version};
use acw_tools::timeline::KeptVersion;
use serde::Serialize;

use crate::workbench::Failure;

/// The versions slice.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct VersionsView {
    /// The original and the project's variants, by name after it. Empty in
    /// a project that has no variant.
    pub variants: Vec<VariantView>,
    /// The kept versions, the newest first.
    pub versions: Vec<VersionView>,
    /// The version the window holds against the project as it is.
    pub comparing: Option<Comparing>,
}

/// One of the designs the user changes over between.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VariantView {
    /// `None` for the original.
    pub id: Option<String>,
    /// What the user calls it. `None` for the original.
    pub name: Option<String>,
    pub open: bool,
    /// The version it is in while it is not open.
    pub version: Option<String>,
}

/// A kept version as a row of the list.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VersionView {
    pub id: String,
    /// When it was kept, as RFC 3339 in UTC. `None` when its file cannot be
    /// read.
    pub at: Option<String>,
    /// What the user calls it, if they gave it a name.
    pub name: Option<String>,
    /// Why it was kept.
    pub reason: Option<Reason>,
    /// The variant it was kept in, by its name now, or its name then when
    /// that one is gone. `None` for the original.
    pub variant: Option<String>,
    /// The parts that were printed from it, by name.
    pub printed: Vec<String>,
    /// The project is as this version has it.
    pub same: bool,
    /// Why it cannot be deleted now.
    pub held: Option<Held>,
    /// Why it cannot be opened.
    pub error: Option<String>,
}

/// What needs a version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Held {
    /// A variant that is not open is in it.
    Variant,
    /// A step that undo or redo reaches opens a variant that is in it.
    Undo,
}

/// The version held against the project. What differs in the parts and the
/// parameters is in the preview slice, as for any change that waits (F-205).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Comparing {
    pub id: String,
    /// What differs beside that.
    pub also: Vec<Also>,
}

/// Something of the whole project that differs between two versions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Also {
    Scale,
    Clearance,
    Components,
    BuildPlates,
    ExportResolution,
}

/// Why the tool `name` has the design kept before it runs: it takes another
/// one's place, or records a print of it. `None` for any other tool.
pub fn kept_before(name: &str) -> Option<Reason> {
    match name.split('@').next()? {
        "open_version" => Some(Reason::Replaced),
        "start_variant" | "open_variant" => Some(Reason::Left),
        "record_print" | "record_plate" => Some(Reason::Printed),
        _ => None,
    }
}

/// The kept versions as the command path reads them.
pub struct InFolder(PathBuf);

impl InFolder {
    pub fn new(root: &Path) -> Self {
        Self(root.to_path_buf())
    }
}

impl acw_tools::Versions for InFolder {
    fn design(&self, id: &str) -> Result<ChangeSet, String> {
        versions::design(&self.0, id).map_err(|err| err.reason())
    }

    fn holding(&self, model: &ProjectState) -> Option<String> {
        let digest = versions::digest(model).ok()?;
        let listed = versions::list(&self.0).into_iter().rev();
        listed
            .filter_map(|listed| listed.version.ok())
            .find(|version| version.digest == digest)
            .map(|version| version.id)
    }
}

/// The files of `references/` the kept versions of the project at `root`
/// use.
pub fn files(root: &Path) -> BTreeSet<String> {
    versions::references(root).into_keys().collect()
}

/// The kept versions of the open project, as last read.
#[derive(Default)]
pub struct Kept {
    root: PathBuf,
    /// The oldest first.
    list: Vec<(String, Result<Version, String>)>,
    /// The committed design's digest, and the revision it is of.
    now: Option<(u64, String)>,
    comparing: Option<Comparing>,
}

impl Kept {
    pub fn of(root: &Path) -> Self {
        let mut kept = Self {
            root: root.to_path_buf(),
            ..Self::default()
        };
        kept.read();
        kept
    }

    fn read(&mut self) {
        let listed = versions::list(&self.root).into_iter();
        self.list = listed
            .map(|listed| (listed.id, listed.version.map_err(|err| err.reason())))
            .collect();
    }

    /// The versions the user kept and named, for the timeline.
    pub fn for_timeline(&self) -> Vec<KeptVersion> {
        self.good().filter_map(in_timeline).collect()
    }

    fn good(&self) -> impl DoubleEndedIterator<Item = &Version> {
        let good = |(_, version): &'_ (String, Result<Version, String>)| version.is_ok();
        self.list
            .iter()
            .filter(move |one| good(one))
            .filter_map(|(_, version)| version.as_ref().ok())
    }

    /// Works out which versions are the project as it is, once for each
    /// revision, and only while there is one to compare with.
    pub fn follow(&mut self, transactions: &Transactions) {
        let revision = transactions.revision();
        if self.list.is_empty() || self.now.as_ref().is_some_and(|(of, _)| *of == revision) {
            return;
        }
        let digest = versions::digest(transactions.state()).ok();
        self.now = digest.map(|digest| (revision, digest));
    }

    /// Keeps the committed design as a new version. The timeline's entry
    /// comes with one the user named.
    pub fn keep(
        &mut self,
        state: &ProjectState,
        reason: Reason,
        name: Option<&str>,
        at: &str,
    ) -> Result<(String, Option<KeptVersion>), Failure> {
        let name = name.map(display::tidy).transpose();
        let name = name.map_err(|reason| Failure::new("version_name", reason))?;
        let open = state.variants().open.as_ref();
        let variant = open.map(|id| InVariant {
            id: id.clone(),
            name: name_of(state.variants(), id).unwrap_or_default(),
        });
        let about = About {
            at: at.to_string(),
            name,
            reason,
            variant,
            prints: BTreeSet::new(),
        };
        let version = versions::keep(&self.root, about, state).map_err(not_kept)?;
        self.read();
        Ok((version.id.clone(), in_timeline(&version)))
    }

    /// Keeps the committed design, unless a version holds it already. The id
    /// is of the version this made.
    pub fn keep_new(
        &mut self,
        state: &ProjectState,
        reason: Reason,
        at: &str,
    ) -> Result<Option<String>, Failure> {
        let digest = versions::digest(state).map_err(not_kept)?;
        if self.good().any(|version| version.digest == digest) {
            return Ok(None);
        }
        self.keep(state, reason, None, at).map(|(id, _)| Some(id))
    }

    /// Takes back a version [`Kept::keep_new`] made for a call that was
    /// refused.
    pub fn take_back(&mut self, made: Option<String>) {
        let Some(id) = made else { return };
        if let Err(err) = versions::delete(&self.root, &id) {
            // It holds the project as it is, so it does no harm.
            crate::report!("a version nobody needs stays: {}", err.reason());
        }
        self.read();
    }

    /// Notes in the version that holds the design of `state` what was just
    /// printed from it: the records that were not in `before`.
    pub fn note_prints(
        &mut self,
        state: &ProjectState,
        before: &BTreeSet<u64>,
    ) -> Result<(), Failure> {
        let digest = versions::digest(state).map_err(not_kept)?;
        let holding = self.good().rev().find(|version| version.digest == digest);
        let Some(id) = holding.map(|version| version.id.clone()) else {
            return Ok(());
        };
        for (print, _) in state.prints().filter(|(id, _)| !before.contains(id)) {
            versions::add_print(&self.root, &id, print).map_err(not_kept)?;
        }
        self.read();
        Ok(())
    }

    pub fn rename(&mut self, id: &str, name: &str) -> Result<(), Failure> {
        let name = display::tidy(name).map_err(|reason| Failure::new("version_name", reason))?;
        versions::rename(&self.root, id, &name).map_err(not_there)?;
        self.read();
        Ok(())
    }

    /// Deletes the version `id`, unless a variant or an undo needs it.
    pub fn delete(&mut self, transactions: &Transactions, id: &str) -> Result<(), Failure> {
        if held(transactions).contains_key(id) {
            return Err(Failure::new("version_held", "a variant is in this version"));
        }
        versions::delete(&self.root, id).map_err(not_there)?;
        self.read();
        Ok(())
    }

    /// The version `id` is staged beside the project now, or none is.
    pub fn compare(&mut self, with: Option<(&str, &Transactions)>) {
        self.comparing = with.map(|(id, transactions)| Comparing {
            id: id.to_string(),
            also: also(&transactions.state().diff(transactions.view())),
        });
    }

    /// The version the window holds against the project.
    pub fn comparing(&self) -> Option<&str> {
        self.comparing
            .as_ref()
            .map(|comparing| comparing.id.as_str())
    }

    pub fn view(&self, transactions: &Transactions) -> VersionsView {
        let state = transactions.state();
        let variants = state.variants();
        let held = held(transactions);
        let prints: BTreeMap<u64, &PrintRecord> = state.prints().collect();
        let names = display::of_parts(state);
        let row = |(id, version): &(String, Result<Version, String>)| {
            let empty = VersionView {
                id: id.clone(),
                at: None,
                name: None,
                reason: None,
                variant: None,
                printed: Vec::new(),
                same: false,
                held: held.get(id.as_str()).copied(),
                error: None,
            };
            let version = match version {
                Ok(version) => version,
                Err(reason) => {
                    return VersionView {
                        error: Some(reason.clone()),
                        ..empty
                    };
                }
            };
            let about = &version.about;
            let was_in = about.variant.as_ref();
            VersionView {
                at: Some(about.at.clone()),
                name: about.name.clone(),
                reason: Some(about.reason),
                variant: was_in.map(|v| name_of(variants, &v.id).unwrap_or(v.name.clone())),
                printed: printed(about, &prints, &names),
                same: self
                    .now
                    .as_ref()
                    .is_some_and(|(_, digest)| *digest == version.digest),
                ..empty
            }
        };
        VersionsView {
            variants: variant_views(variants),
            versions: self.list.iter().rev().map(row).collect(),
            comparing: self.comparing.clone(),
        }
    }
}

/// The original and the variants after it, by name.
fn variant_views(variants: &Variants) -> Vec<VariantView> {
    if variants.is_empty() {
        return Vec::new();
    }
    let view = |id: Option<&str>, name: Option<&str>| VariantView {
        id: id.map(str::to_string),
        name: name.map(str::to_string),
        open: variants.open.as_deref() == id,
        version: variants.held(id).map(str::to_string),
    };
    let mut named: Vec<(&str, &str)> = variants
        .variants
        .iter()
        .map(|(id, variant)| (id.as_str(), variant.name.as_str()))
        .collect();
    named.sort_by_key(|(_, name)| display::folded(name));
    let named = named
        .into_iter()
        .map(|(id, name)| view(Some(id), Some(name)));
    std::iter::once(view(None, None)).chain(named).collect()
}

/// The versions that cannot be deleted now, and what needs each.
fn held(transactions: &Transactions) -> BTreeMap<&str, Held> {
    let now = transactions.state().variants().holding();
    let mut held: BTreeMap<&str, Held> = transactions
        .variants_in_reach()
        .flat_map(Variants::holding)
        .map(|id| (id, Held::Undo))
        .collect();
    held.extend(now.map(|id| (id, Held::Variant)));
    held
}

/// The parts that were printed from a version, each once, by the name it had
/// when it was printed.
fn printed(
    about: &About,
    prints: &BTreeMap<u64, &PrintRecord>,
    names: &BTreeMap<String, String>,
) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    for print in about.prints.iter().filter_map(|id| prints.get(id)) {
        let name = print
            .name
            .clone()
            .or_else(|| names.get(&print.part).cloned())
            .unwrap_or_else(|| display::from_id(&print.part));
        if !parts.contains(&name) {
            parts.push(name);
        }
    }
    parts
}

fn also(change: &ChangeSet) -> Vec<Also> {
    [
        (change.scale.is_some(), Also::Scale),
        (change.clearance_mm.is_some(), Also::Clearance),
        (!change.components.is_empty(), Also::Components),
        (change.plates.is_some(), Also::BuildPlates),
        (change.export_resolution.is_some(), Also::ExportResolution),
    ]
    .into_iter()
    .filter_map(|(differs, also)| differs.then_some(also))
    .collect()
}

fn name_of(variants: &Variants, id: &str) -> Option<String> {
    variants
        .variants
        .get(id)
        .map(|variant| variant.name.clone())
}

/// A version the user kept, as the timeline has it. The app's own are none
/// of its entries: the step or the print they belong to is one.
fn in_timeline(version: &Version) -> Option<KeptVersion> {
    let name = version.about.name.clone()?;
    (version.about.reason == Reason::Kept).then(|| KeptVersion {
        id: version.id.clone(),
        at: version.about.at.clone(),
        name,
    })
}

fn not_kept(err: acw_store::Error) -> Failure {
    Failure::new("version_not_kept", err.to_string())
}

fn not_there(err: acw_store::Error) -> Failure {
    Failure::new("version_unreadable", err.to_string())
}
