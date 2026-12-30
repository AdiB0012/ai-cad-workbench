//! A slicer's own presets with every setting, by name (F-510).
//!
//! The import of a printer ([`crate::slicer`]) reads a few values of the
//! printer presets. A job for the command line needs more: the printer's,
//! the process and the filament preset, each with all it takes from its
//! parents, since Bambu Studio's command line looks up no parent itself and
//! fills what is missing with its defaults. Nothing here knows what a
//! setting means.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use serde_json::Value;

use super::Unsuited;
use crate::slicer::cache::{self, Held};
use crate::slicer::orca::{is_inside, string, texts, version};
use crate::slicer::presets::{MAX_DEPTH, split_list};
use crate::slicer::prusa::ini;
use crate::slicer::{read_bytes, read_text, stem};

/// Settings by name, each as the slicer writes it: a text, or a list of
/// texts.
pub(super) type Settings = BTreeMap<String, Value>;

/// What a preset is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Kind {
    Printer,
    /// The layers, walls and infill, which the slicers call the process or
    /// the print settings.
    Process,
    Filament,
    /// What the printers of one kind have in common, whatever their nozzle:
    /// no preset, but a file beside them.
    Model,
}

impl Kind {
    const ALL: [Self; 4] = [Self::Printer, Self::Process, Self::Filament, Self::Model];

    /// Its list in a vendor's index file.
    fn list(self) -> &'static str {
        match self {
            Self::Printer => "machine_list",
            Self::Process => "process_list",
            Self::Filament => "filament_list",
            Self::Model => "machine_model_list",
        }
    }

    /// Its folder among the presets the user saved in Bambu Studio and
    /// OrcaSlicer.
    fn folder(self) -> &'static str {
        match self {
            Self::Printer => "machine",
            Self::Process => "process",
            Self::Filament => "filament",
            Self::Model => "machine_model",
        }
    }

    /// Its section, and its folder, in PrusaSlicer.
    fn section(self) -> &'static str {
        match self {
            Self::Printer => "printer",
            Self::Process => "print",
            Self::Filament => "filament",
            Self::Model => "printer_model",
        }
    }
}

/// What a preset's file says of the preset rather than of the print. A
/// child does not take it from its parent, and the command line does not
/// need it. The id of a filament does come from the parent, and Bambu
/// Connect needs it (F-807).
const ABOUT: [&str; 13] = [
    "name",
    "type",
    "from",
    "inherits",
    "include",
    "instantiation",
    "setting_id",
    "description",
    "renamed_from",
    "version",
    "base_id",
    "user_id",
    "updated_time",
];

/// One preset, with its own settings alone.
#[derive(Debug, Clone, Default)]
struct Own {
    /// The presets it builds on, in the order they apply.
    parents: Vec<String>,
    /// Whether the slicer offers it. Others exist only to be built on.
    selectable: bool,
    settings: Settings,
}

impl Own {
    /// A preset's JSON file.
    fn of_json(text: &str) -> Result<Self, String> {
        let json: Value = serde_json::from_str(text).map_err(|err| err.to_string())?;
        let fields = json.as_object().ok_or("the file is not a JSON object")?;
        let written = |value: &Value| match value {
            Value::Array(_) => Some(texts(value).into()),
            one => texts(one).into_iter().next().map(Value::from),
        };
        Ok(Self {
            parents: std::iter::once(string(&json["inherits"]).to_string())
                .chain(texts(&json["include"]))
                .filter(|parent| !parent.is_empty())
                .collect(),
            selectable: string(&json["instantiation"]) != "false",
            settings: fields
                .iter()
                .filter(|(key, _)| !ABOUT.contains(&key.as_str()))
                .filter_map(|(key, value)| Some((key.clone(), written(value)?)))
                .collect(),
        })
    }

    fn of_held(held: &Held) -> Self {
        Self {
            parents: held.parents.clone(),
            selectable: held.selectable,
            settings: held
                .settings
                .iter()
                .filter(|(key, _)| !ABOUT.contains(&&**key))
                .map(|(key, value)| (key.to_string(), value.json()))
                .collect(),
        }
    }

    /// The lines of a preset in an INI file.
    fn of_ini<'a>(name: &str, lines: impl Iterator<Item = (&'a str, &'a str)>) -> Self {
        let mut own = Self {
            selectable: !name.starts_with('*'),
            ..Self::default()
        };
        for (key, value) in lines {
            if key == "inherits" {
                own.parents = split_list(value);
            } else if !ABOUT.contains(&key) {
                own.settings.insert(key.to_string(), value.into());
            }
        }
        own
    }
}

/// Where the presets of one vendor, or the user's own, are read from.
enum Shelf {
    /// A JSON file each, read when it is asked for: Bambu Studio has
    /// thousands of them.
    Files(HashMap<(Kind, String), PathBuf>),
    /// A vendor's binary file of OrcaSlicer 2.5.
    Binary(HashMap<(Kind, String), Held>),
    /// An INI file of PrusaSlicer's.
    Read(HashMap<(Kind, String), Own>),
}

impl Shelf {
    fn has(&self, kind: Kind, name: &str) -> bool {
        self.names(kind).any(|n| n == name)
    }

    fn names(&self, kind: Kind) -> Box<dyn Iterator<Item = &str> + '_> {
        fn of<T>(map: &HashMap<(Kind, String), T>, kind: Kind) -> impl Iterator<Item = &str> {
            map.keys()
                .filter(move |(k, _)| *k == kind)
                .map(|(_, name)| name.as_str())
        }
        match self {
            Self::Files(map) => Box::new(of(map, kind)),
            Self::Binary(map) => Box::new(of(map, kind)),
            Self::Read(map) => Box::new(of(map, kind)),
        }
    }

    fn own(&self, kind: Kind, name: &str) -> Option<Result<Own, String>> {
        let key = (kind, name.to_string());
        match self {
            Self::Files(map) => map
                .get(&key)
                .map(|path| read_text(path).and_then(|text| Own::of_json(&text))),
            Self::Binary(map) => map.get(&key).map(|held| Ok(Own::of_held(held))),
            Self::Read(map) => map.get(&key).cloned().map(Ok),
        }
    }

    /// The presets of the vendor `id` in `folder`, from its JSON files or
    /// its binary file, whichever is newer, as OrcaSlicer picks them. `None`
    /// when the folder has neither, or neither reads.
    fn vendor(folder: &Path, id: &str) -> Option<Self> {
        let index = read_text(&folder.join(format!("{id}.json")))
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok());
        let binary = read_bytes(&folder.join(format!("{id}.opc")))
            .ok()
            .and_then(|bytes| cache::read_all(&bytes).ok());
        match (index, binary) {
            (Some(index), Some(binary))
                if version(string(&index["version"])) > version(&binary.version) =>
            {
                Some(Self::listed(&folder.join(id), &index))
            }
            (_, Some(binary)) => Some(Self::binary(binary)),
            (Some(index), None) => Some(Self::listed(&folder.join(id), &index)),
            (None, None) => None,
        }
    }

    fn binary(presets: cache::Presets) -> Self {
        let keyed = |kind: Kind, list: Vec<Held>| {
            list.into_iter()
                .map(move |held| ((kind, held.name.clone()), held))
        };
        Self::Binary(
            keyed(Kind::Printer, presets.printers)
                .chain(keyed(Kind::Process, presets.processes))
                .chain(keyed(Kind::Filament, presets.filaments))
                .chain(keyed(Kind::Model, presets.models))
                .collect(),
        )
    }

    /// The JSON files a vendor's index lists in its `folder`.
    fn listed(folder: &Path, index: &Value) -> Self {
        let mut files = HashMap::new();
        for kind in Kind::ALL {
            for listed in index[kind.list()].as_array().into_iter().flatten() {
                let path = Path::new(string(&listed["sub_path"]));
                if is_inside(path) {
                    let name = string(&listed["name"]).to_string();
                    files.insert((kind, name), folder.join(path));
                }
            }
        }
        Self::Files(files)
    }

    /// The presets the user saved in Bambu Studio or OrcaSlicer, which name
    /// them by their files.
    fn users(folder: &Path) -> Self {
        let mut files = HashMap::new();
        for kind in Kind::ALL {
            let saved = folder.join(kind.folder());
            for folder in [saved.join("base"), saved] {
                for path in list(&folder, "json") {
                    files.insert((kind, stem(&path)), path);
                }
            }
        }
        Self::Files(files)
    }

    /// The presets of a vendor's INI file.
    fn sections(text: &str) -> Self {
        let mut found: HashMap<(Kind, String), Vec<(&str, &str)>> = HashMap::new();
        for line in ini(text) {
            for kind in Kind::ALL {
                if let Some(name) = line
                    .section
                    .strip_prefix(kind.section())
                    .and_then(|rest| rest.strip_prefix(':'))
                {
                    let lines = found.entry((kind, name.trim().to_string())).or_default();
                    lines.push((line.key, line.value));
                }
            }
        }
        let read = found.into_iter().map(|((kind, name), lines)| {
            let own = Own::of_ini(&name, lines.into_iter());
            ((kind, name), own)
        });
        Self::Read(read.collect())
    }

    /// The printers the user saved in PrusaSlicer, each a file with every
    /// setting: it needs no parent.
    fn users_ini(folder: &Path) -> Self {
        let mut read = HashMap::new();
        for path in list(&folder.join(Kind::Printer.section()), "ini") {
            if let Ok(text) = read_text(&path) {
                let name = stem(&path);
                let lines = ini(&text);
                let lines = lines.iter().filter(|line| line.section.is_empty());
                let mut own = Own::of_ini(&name, lines.map(|line| (line.key, line.value)));
                own.parents.clear();
                read.insert((Kind::Printer, name), own);
            }
        }
        Self::Read(read)
    }
}

/// The files in `folder` whose name ends in `.extension`, by name.
fn list(folder: &Path, extension: &str) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == extension))
        .collect();
    paths.sort();
    paths
}

/// The vendor whose filaments every other vendor of OrcaSlicer may use.
const LIBRARY: &str = "OrcaFilamentLibrary";

/// The presets a job for one printer can take its settings from.
pub(super) struct Presets {
    /// The user's own come first, then the printer's vendor, then
    /// OrcaSlicer's library of filaments.
    shelves: Vec<Shelf>,
    /// The first of the shelves that is not the user's.
    vendor: usize,
    /// Full settings worked out before.
    done: RefCell<HashMap<(Kind, usize, String), Rc<Settings>>>,
}

/// A preset with everything it takes from its parents.
#[derive(Debug, Clone)]
pub(super) struct Full {
    pub name: String,
    /// The vendor's preset the user's one builds on, or the name itself:
    /// what other presets say they are compatible with.
    pub system: String,
    pub settings: Settings,
}

impl Presets {
    fn new(users: Option<Shelf>, vendors: Vec<Shelf>) -> Self {
        let vendor = usize::from(users.is_some());
        Self {
            shelves: users.into_iter().chain(vendors).collect(),
            vendor,
            done: RefCell::default(),
        }
    }

    /// The presets of Bambu Studio or OrcaSlicer for the printer preset
    /// `printer`: the user's in `users`, and those of the vendor that has
    /// it, or has the one it builds on. The vendors are looked for in
    /// `folders`, `first` before the others.
    pub(super) fn of_json(
        users: &Path,
        folders: &[PathBuf],
        first: &str,
        printer: &str,
    ) -> Result<Self, Unsuited> {
        let own = Shelf::users(users);
        let system = system_name(&own, printer)?;
        let mut ids: Vec<(&PathBuf, String)> = Vec::new();
        for folder in folders {
            for path in ["json", "opc"].iter().flat_map(|e| list(folder, e)) {
                let id = stem(&path);
                if !ids.iter().any(|(_, known)| *known == id) {
                    ids.push((folder, id));
                }
            }
        }
        if ids.is_empty() {
            return Err(Unsuited::NoPresets);
        }
        ids.sort_by_key(|(_, id)| id != first);
        let vendor = ids
            .iter()
            .filter(|(_, id)| id != LIBRARY)
            .filter_map(|(folder, id)| Shelf::vendor(folder, id))
            .find(|shelf| shelf.has(Kind::Printer, &system))
            .ok_or(Unsuited::Printer)?;
        let library = ids
            .iter()
            .find(|(_, id)| id == LIBRARY)
            .and_then(|(folder, id)| Shelf::vendor(folder, id));
        Ok(Self::new(
            Some(own),
            std::iter::once(vendor).chain(library).collect(),
        ))
    }

    /// The presets of PrusaSlicer for the printer preset `printer`, in its
    /// settings `folder`.
    pub(super) fn of_ini(folder: &Path, printer: &str) -> Result<Self, Unsuited> {
        let own = Shelf::users_ini(folder);
        let vendors: Vec<Shelf> = list(&folder.join("vendor"), "ini")
            .iter()
            .filter_map(|path| read_text(path).ok())
            .map(|text| Shelf::sections(&text))
            .collect();
        if vendors.is_empty() {
            return Err(Unsuited::NoPresets);
        }
        // The user's printer names the vendor's print settings by default,
        // so the vendor that has those is the printer's.
        let process = own.own(Kind::Printer, printer).and_then(|own| {
            let own = own.ok()?;
            Some(string(own.settings.get("default_print_profile")?).to_string())
        });
        let vendor = vendors
            .into_iter()
            .find(|shelf| match &process {
                Some(process) => shelf.has(Kind::Process, process),
                None => shelf.has(Kind::Printer, printer),
            })
            .ok_or(Unsuited::Printer)?;
        Ok(Self::new(Some(own), vec![vendor]))
    }

    /// The names of the vendor's presets of `kind` that the slicer may
    /// offer, by name.
    pub(super) fn names(&self, kind: Kind) -> Vec<&str> {
        let mut names: Vec<&str> = self.shelves[self.vendor..]
            .iter()
            .flat_map(|shelf| shelf.names(kind))
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    }

    /// Whether the slicer offers the preset itself.
    pub(super) fn is_offered(&self, kind: Kind, name: &str) -> bool {
        self.shelves
            .iter()
            .find_map(|shelf| shelf.own(kind, name))
            .is_some_and(|own| own.is_ok_and(|own| own.selectable))
    }

    /// The preset `name` with all its settings. `None` when there is none
    /// of that name.
    pub(super) fn full(&self, kind: Kind, name: &str) -> Option<Result<Full, Unsuited>> {
        let shelf = self
            .shelves
            .iter()
            .position(|shelf| shelf.has(kind, name))?;
        let full = self
            .resolve(kind, shelf, name, &mut Vec::new())
            .and_then(|settings| {
                let system = if shelf < self.vendor {
                    system_name(&self.shelves[shelf], name)?
                } else {
                    name.to_string()
                };
                Ok(Full {
                    name: name.to_string(),
                    system,
                    settings: (*settings).clone(),
                })
            });
        Some(full)
    }

    /// The shelf a preset on `shelf` finds its parent `name` on. A vendor's
    /// preset builds on the vendor's own, or on the library's. A user's
    /// names its parent without the vendor, whose presets come first.
    fn parent(&self, kind: Kind, shelf: usize, name: &str) -> Option<usize> {
        let from = shelf.max(self.vendor);
        (from..self.shelves.len())
            .chain(0..self.vendor)
            .find(|&at| (at >= self.vendor || at == shelf) && self.shelves[at].has(kind, name))
    }

    /// `line` holds the presets that build on this one.
    fn resolve(
        &self,
        kind: Kind,
        shelf: usize,
        name: &str,
        line: &mut Vec<(usize, String)>,
    ) -> Result<Rc<Settings>, Unsuited> {
        let key = (kind, shelf, name.to_string());
        if let Some(done) = self.done.borrow().get(&key) {
            return Ok(Rc::clone(done));
        }
        let unreadable = |detail: String| Unsuited::Unreadable {
            detail: format!("{name}: {detail}"),
        };
        let place = (shelf, name.to_string());
        if line.contains(&place) || line.len() >= MAX_DEPTH {
            return Err(unreadable("the presets it builds on never end".into()));
        }
        let own = self.shelves[shelf]
            .own(kind, name)
            .ok_or_else(|| unreadable("it is not there".into()))?
            .map_err(unreadable)?;
        line.push(place);
        let mut settings = Settings::new();
        for parent in &own.parents {
            let at = self.parent(kind, shelf, parent).ok_or_else(|| {
                unreadable(format!("it builds on {parent:?}, which is not there"))
            })?;
            let parent = self.resolve(kind, at, parent, line)?;
            settings.extend(parent.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        line.pop();
        settings.extend(own.settings);
        let settings = Rc::new(settings);
        self.done.borrow_mut().insert(key, Rc::clone(&settings));
        Ok(settings)
    }
}

/// The first preset the printer `name` builds on that is not one of
/// `users`, or `name` itself.
fn system_name(users: &Shelf, name: &str) -> Result<String, Unsuited> {
    let mut name = name.to_string();
    for _ in 0..MAX_DEPTH {
        let Some(own) = users.own(Kind::Printer, &name) else {
            return Ok(name);
        };
        let own = own.map_err(|detail| Unsuited::Unreadable {
            detail: format!("{name}: {detail}"),
        })?;
        match own.parents.first() {
            Some(parent) if *parent != name => name.clone_from(parent),
            // A printer the user made from nothing has no vendor.
            _ => return Ok(name),
        }
    }
    Err(Unsuited::Unreadable {
        detail: format!("{name}: the presets it builds on never end"),
    })
}
