//! The kept versions of a project: `versions/` (F-114; architecture,
//! "Versions and variants").
//!
//! A version is one small file, `versions/<id>.json`, named after the time
//! it was kept. It says why and from what it was kept, and holds the design
//! ([`acw_core::variants`]) but for the parts' feature graphs: those lie in
//! `versions/parts/`, each once, named by the SHA-256 of its text. So ten
//! versions of a car that differ in one part take little more room than one.
//!
//! - [`keep`] writes the graphs first and the version last, each through a
//!   rename. A crash in between leaves graphs nobody names, and no version
//!   that lacks one (NF-08).
//! - Nothing here writes to the project's own files, and an open version is
//!   only read. So keeping one can lose neither it nor the project.
//! - [`list`] never fails over one bad file: it says what is wrong with it,
//!   and the project opens as before.
//!
//! The files are text in a stable order, for the user's own git. The app
//! itself never runs git: the folder may lie in a repository of the user's.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use acw_core::display::tidy;
use acw_core::reference::Format;
use acw_core::variants::{is_version_id, name_problem};
use acw_core::{ChangeSet, ProjectState, ReferenceFile};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, io};
use crate::files::{TEMP_SUFFIX, from_json, read_text, to_json, write_atomic};
use crate::layout;
use crate::project::read_versioned;
use crate::references::{is_file, is_folder, own_folder, sha256_hex};

/// The schema version of a version's file this module reads and writes.
pub const SCHEMA_VERSION: u32 = 1;

const EXTENSION: &str = ".json";

/// Why a version was kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// The user kept it and gave it a name.
    Kept,
    /// Something was printed from it (F-903).
    Printed,
    /// The user opened another variant.
    Left,
    /// The user went back to another version.
    Replaced,
}

/// The variant a version was kept in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InVariant {
    pub id: String,
    /// What it was called then, for when it is gone.
    pub name: String,
}

/// What a version's file says about it, beside the design.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct About {
    /// When it was kept, as RFC 3339.
    pub at: String,
    /// What the user calls it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub reason: Reason,
    /// The variant that was open. None for the original.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<InVariant>,
    /// The print records of what was printed from it, by id, each with the
    /// time it was recorded: an undo gives an id free again.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub prints: BTreeMap<u64, String>,
}

impl About {
    fn problem(&self) -> Option<String> {
        let name = self.name.as_deref().and_then(name_problem);
        name.map(|reason| format!("its name is not one: {reason}"))
    }
}

/// A version as [`list`] gives it.
#[derive(Debug, Clone, PartialEq)]
pub struct Version {
    pub id: String,
    pub about: About,
    /// [`digest`] of the design it holds.
    pub digest: String,
    /// What it says of the files the design uses.
    pub references: BTreeMap<String, ReferenceFile>,
}

/// A file of `versions/`: the version, or why it cannot be read.
#[derive(Debug)]
pub struct Listed {
    pub id: String,
    pub version: Result<Version, Error>,
}

/// The files of `references/` the kept versions use.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Used {
    /// Each with what the newest version says of it. `None` when this app
    /// cannot read that.
    pub files: BTreeMap<String, Option<ReferenceFile>>,
    /// One of the versions cannot be read, so it may use any file.
    pub any: bool,
}

impl Used {
    /// Whether git may go on taking `file`, which only the versions use: the
    /// newest one that names it says so, or nobody can tell.
    pub(crate) fn shares(&self, file: &str) -> bool {
        match self.files.get(file) {
            Some(record) => record.as_ref().is_none_or(|record| record.may_share),
            None => self.any,
        }
    }
}

/// `versions/<id>.json`. What is said of it is a field of its own, not
/// flattened: `flatten` would let an unknown field through, and the next
/// rename of the version would drop it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct VersionFile {
    schema_version: u32,
    about: About,
    /// The design as a change set, each part's feature graph replaced by the
    /// name of its file in `versions/parts/`.
    design: Value,
}

/// A design as `versions/` holds it.
struct Packed {
    design: Value,
    /// Each part's feature graph as text, by the text's SHA-256.
    graphs: BTreeMap<String, String>,
}

/// Every version of the project at `root`, oldest first.
pub fn list(root: &Path) -> Vec<Listed> {
    let dir = folder(root);
    if !is_folder(&dir) {
        return Vec::new();
    }
    let mut ids: Vec<String> = fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter_map(|name| name.strip_suffix(EXTENSION).map(String::from))
        .filter(|id| is_version_id(id))
        .collect();
    ids.sort_by_key(|id| order(id));
    ids.into_iter()
        .map(|id| Listed {
            version: version(root, &id),
            id,
        })
        .collect()
}

/// Keeps the design of `state` as a new version.
pub fn keep(root: &Path, about: About, state: &ProjectState) -> Result<Version, Error> {
    let dir = folder(root);
    let invalid = |message: String| Error::Invalid {
        path: dir.clone(),
        message,
    };
    if let Some(reason) = about.problem() {
        return Err(invalid(reason));
    }
    let base: String = about
        .at
        .chars()
        .map(|c| if matches!(c, ':' | '.' | '+') { '-' } else { c })
        .collect();
    if !is_version_id(&base) {
        return Err(invalid(format!("{:?} is no time", about.at)));
    }
    let packed = packed(state)?;
    own_folder(&dir)?;
    let graphs = dir.join(layout::VERSION_PARTS);
    own_folder(&graphs)?;
    for (name, text) in &packed.graphs {
        // One that is there already is only written again when it is broken.
        if graph(root, name).is_err() {
            write_atomic(&graphs.join(format!("{name}{EXTENSION}")), text)?;
        }
    }
    let id = std::iter::once(base.clone())
        .chain((2u32..).map(|n| format!("{base}-{n}")))
        .find(|id| fs::symlink_metadata(path_of(root, id)).is_err())
        .unwrap_or(base);
    let file = VersionFile {
        schema_version: SCHEMA_VERSION,
        about,
        design: packed.design,
    };
    write(root, &id, &file)?;
    described(root, &id, file)
}

/// The design a version holds, as a change to a project without anything.
/// An error when a part of it is not there, or is not the one it was.
pub fn design(root: &Path, id: &str) -> Result<ChangeSet, Error> {
    let file = read(root, id)?;
    let mut change = typed(root, id, &file.design)?;
    for graph_of in change.parts.values_mut() {
        if let Some(name) = graph_of.as_ref() {
            *graph_of = Some(graph(root, name.as_str().unwrap_or_default())?);
        }
    }
    Ok(change)
}

/// Gives a version another name.
pub fn rename(root: &Path, id: &str, name: &str) -> Result<Version, Error> {
    let name = tidy(name).map_err(|message| Error::Invalid {
        path: path_of(root, id),
        message,
    })?;
    change(root, id, |about| about.name = Some(name))
}

/// Notes that print record `print`, recorded at the time `at`, was printed
/// from a version.
pub fn add_print(root: &Path, id: &str, print: u64, at: &str) -> Result<Version, Error> {
    change(root, id, |about| {
        about.prints.insert(print, at.to_string());
    })
}

/// Deletes a version, and the feature graphs no other version has.
pub fn delete(root: &Path, id: &str) -> Result<(), Error> {
    let path = existing(root, id)?;
    fs::remove_file(&path).map_err(io(&path))?;
    sweep(root);
    Ok(())
}

/// What tells the design of `state` from another: the SHA-256 of what a
/// version of it would hold. What is known of a file the project brought in
/// is left out, since that is a fact about the file (F-709).
pub fn digest(state: &ProjectState) -> Result<String, Error> {
    packed(state).map(|packed| digest_of(&packed.design))
}

/// The newest version that holds the design of `state`, and opens. One that
/// lost a feature graph, or whose graph was changed from outside, does not
/// hold it any more.
pub fn holding(root: &Path, state: &ProjectState) -> Result<Option<Version>, Error> {
    let digest = digest(state)?;
    let good = list(root).into_iter().rev().flat_map(|one| one.version);
    let mut same = good.filter(|version| version.digest == digest);
    Ok(same.find(|version| design(root, &version.id).is_ok()))
}

/// The files the kept versions use. `references/` keeps them as long as a
/// version does, also one that cannot be opened: a newer app may open it.
pub fn references(root: &Path) -> Used {
    let mut used = Used::default();
    for listed in list(root) {
        match listed.version {
            Ok(version) => {
                let files = version.references.into_iter();
                used.files.extend(files.map(|(file, it)| (file, Some(it))));
            }
            Err(_) => match named(root, &listed.id) {
                Some(files) => used.files.extend(files),
                None => used.any = true,
            },
        }
    }
    // A shared project may name anything here, and git reads these names.
    used.files.retain(|file, _| Format::of(file).is_some());
    used
}

/// The files a version names that cannot be opened. `None` when nobody can
/// tell: a newer app may name them elsewhere.
fn named(root: &Path, id: &str) -> Option<BTreeMap<String, Option<ReferenceFile>>> {
    let path = existing(root, id).ok()?;
    let file: Value = from_json(&path, &read_text(&path).ok()?).ok()?;
    if file.get("schema_version")?.as_u64()? != u64::from(SCHEMA_VERSION) {
        return None;
    }
    let files = match file.get("design")?.as_object()?.get("references") {
        Some(files) => files.as_object()?.clone(),
        None => serde_json::Map::new(),
    };
    let read = |(file, it)| (file, serde_json::from_value(it).ok());
    Some(files.into_iter().map(read).collect())
}

fn folder(root: &Path) -> PathBuf {
    root.join(layout::VERSIONS)
}

fn path_of(root: &Path, id: &str) -> PathBuf {
    folder(root).join(format!("{id}{EXTENSION}"))
}

/// Oldest first, and within one second in the order they were kept.
fn order(id: &str) -> (String, u32) {
    match id.rsplit_once("Z-") {
        Some((at, n)) => (format!("{at}Z"), n.parse().unwrap_or(u32::MAX)),
        None => (id.to_string(), 1),
    }
}

/// The path of a version's file that is there. A link is none.
fn existing(root: &Path, id: &str) -> Result<PathBuf, Error> {
    let path = path_of(root, id);
    if !is_version_id(id) || !is_folder(&folder(root)) || !is_file(&path) {
        return Err(Error::Invalid {
            path: folder(root),
            message: "the version is not there".into(),
        });
    }
    Ok(path)
}

fn read(root: &Path, id: &str) -> Result<VersionFile, Error> {
    let path = existing(root, id)?;
    let gone = || Error::Invalid {
        path: path.clone(),
        message: "the version is not there".into(),
    };
    let file = read_versioned::<VersionFile>(&path, SCHEMA_VERSION)?.ok_or_else(gone)?;
    match file.about.problem() {
        Some(message) => Err(Error::Invalid { path, message }),
        None => Ok(file),
    }
}

fn write(root: &Path, id: &str, file: &VersionFile) -> Result<(), Error> {
    let path = path_of(root, id);
    write_atomic(&path, &to_json(&path, file)?)
}

fn change(root: &Path, id: &str, edit: impl FnOnce(&mut About)) -> Result<Version, Error> {
    let mut file = read(root, id)?;
    edit(&mut file.about);
    if let Some(message) = file.about.problem() {
        return Err(Error::Invalid {
            path: path_of(root, id),
            message,
        });
    }
    write(root, id, &file)?;
    described(root, id, file)
}

/// A version for the list. An error when a part of it is not there; whether
/// the part is the one it was is checked when the version is opened.
fn version(root: &Path, id: &str) -> Result<Version, Error> {
    let file = read(root, id)?;
    described(root, id, file)
}

fn described(root: &Path, id: &str, file: VersionFile) -> Result<Version, Error> {
    let design = typed(root, id, &file.design)?;
    let graphs = folder(root).join(layout::VERSION_PARTS);
    for name in names(&design) {
        let path = graphs.join(format!("{name}{EXTENSION}"));
        if !is_folder(&graphs) || !is_file(&path) {
            return Err(Error::Invalid {
                path,
                message: "a part of the version is not there".into(),
            });
        }
    }
    Ok(Version {
        id: id.to_string(),
        about: file.about,
        digest: digest_of(&file.design),
        references: design
            .references
            .into_iter()
            .filter_map(|(file, record)| Some((file, record?)))
            .collect(),
    })
}

/// The design of a version's file. A kind of item this app does not know is
/// refused: opened without it, the version would not be what was kept
/// (NF-22).
fn typed(root: &Path, id: &str, design: &Value) -> Result<ChangeSet, Error> {
    let path = path_of(root, id);
    let invalid = |message: String| Error::Invalid {
        path: path.clone(),
        message,
    };
    let change: ChangeSet =
        serde_json::from_value(design.clone()).map_err(|err| invalid(err.to_string()))?;
    let known = serde_json::to_value(&change).map_err(|err| invalid(err.to_string()))?;
    let unknown = design
        .as_object()
        .into_iter()
        .flat_map(serde_json::Map::keys)
        .find(|key| known.get(key.as_str()).is_none());
    if let Some(key) = unknown {
        return Err(invalid(format!("this app does not know its {key:?}")));
    }
    if names(&change).any(|name| !is_hash(name)) {
        return Err(invalid("a part of it has no file's name".into()));
    }
    Ok(change)
}

/// The names of the feature graphs a packed design holds.
fn names(design: &ChangeSet) -> impl Iterator<Item = &str> {
    design
        .parts
        .values()
        .flatten()
        .map(|name| name.as_str().unwrap_or_default())
}

fn is_hash(name: &str) -> bool {
    name.len() == 64 && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A part's feature graph out of `versions/parts/`, when it is the one its
/// name says. Git for Windows may have turned the line ends, which changes
/// nothing in JSON.
fn graph(root: &Path, name: &str) -> Result<Value, Error> {
    let dir = folder(root).join(layout::VERSION_PARTS);
    let path = dir.join(format!("{name}{EXTENSION}"));
    let invalid = |message: &str| Error::Invalid {
        path: path.clone(),
        message: message.into(),
    };
    if !is_hash(name) || !is_folder(&dir) || !is_file(&path) {
        return Err(invalid("a part of the version is not there"));
    }
    let text = read_text(&path)?.replace("\r\n", "\n");
    if sha256_hex(text.as_bytes()) != name {
        return Err(invalid(
            "a part of the version is not the one that was kept",
        ));
    }
    from_json(&path, &text)
}

fn packed(state: &ProjectState) -> Result<Packed, Error> {
    let mut design = state.design();
    let here = Path::new(layout::VERSIONS);
    let mut graphs = BTreeMap::new();
    for graph in design.parts.values_mut().flatten() {
        // As the project's own files hold it: a mirrored part as its link.
        let text = to_json(here, &*acw_core::mirrored::as_written(graph))?;
        let name = sha256_hex(text.as_bytes());
        *graph = Value::String(name.clone());
        graphs.insert(name, text);
    }
    let design = serde_json::to_value(&design).map_err(|err| Error::Json {
        path: here.to_path_buf(),
        message: err.to_string(),
    })?;
    Ok(Packed { design, graphs })
}

fn digest_of(design: &Value) -> String {
    let mut design = design.clone();
    if let Some(items) = design.as_object_mut() {
        items.remove("references");
    }
    sha256_hex(design.to_string().as_bytes())
}

/// Removes the feature graphs no version names, and what a crash left half
/// written. While one version cannot be read nobody knows which graphs it
/// needs, so all of them stay.
fn sweep(root: &Path) {
    let mut needed = BTreeSet::new();
    for listed in list(root) {
        let design = read(root, &listed.id).and_then(|file| typed(root, &listed.id, &file.design));
        let Ok(design) = design else { return };
        needed.extend(names(&design).map(|name| format!("{name}{EXTENSION}")));
    }
    let graphs = folder(root).join(layout::VERSION_PARTS);
    if !is_folder(&graphs) {
        return;
    }
    for entry in fs::read_dir(&graphs).into_iter().flatten().flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let ours = name.strip_suffix(EXTENSION).is_some_and(is_hash) && !needed.contains(&name);
        if ours || name.ends_with(TEMP_SUFFIX) {
            // Best effort: one that stays only takes room.
            let _ = fs::remove_file(entry.path());
        }
    }
}
