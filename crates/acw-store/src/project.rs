//! Creating, opening and saving a project folder (F-100).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use acw_core::{
    Blueprint, Cable, Decision, Element, Interface, Layout, MovingJoint, Placement, Plates, Prices,
    ProjectPlan, ReferenceFile, Resolution, Variants, assembly, blueprint, decisions, interface,
    layout as project_layout, plates, prices, project_plan, reference, skeleton, variants,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::error::{Error, io};
use crate::files::{
    from_json, from_toml, read_text, to_json, to_toml, write_atomic, write_atomic_bytes,
};
use crate::layout;
use crate::migrate::{SCHEMA_VERSION, Step, TOML_STEPS, migrate, version_of};

/// `project.toml` (D-01).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema_version: u32,
    pub name: String,
    /// The unit values are entered and shown in. Only `mm` in R1 (NF-21).
    pub units: String,
    /// How large the project's reference and body geometry is beside the
    /// real thing, 1/7 for a 1:7 car (F-103). Components always keep their
    /// real size.
    #[serde(default = "one")]
    pub scale: f64,
    /// How fine the project's 3MF and STL exports are (F-702). Left out at
    /// the finest, where every project starts.
    #[serde(default, skip_serializing_if = "is_finest")]
    pub export_resolution: Resolution,
    /// The default manufacturing target, by its name in `targets.lock`
    /// (F-800). None until a target is chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

fn one() -> f64 {
    1.0
}

/// A `skip_serializing_if`, which hands its field over by reference.
#[expect(clippy::trivially_copy_pass_by_ref)]
fn is_finest(resolution: &Resolution) -> bool {
    *resolution == Resolution::Fine
}

/// `params.toml`: each parameter's expression as written (F-102). Whether an
/// expression is valid is decided by `acw-core`, not here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub schema_version: u32,
    #[serde(default)]
    pub parameters: BTreeMap<String, String>,
}

/// `targets.lock`: the project's manufacturing targets by name, each with
/// the values it pins (F-800, AD-13). What the values mean is decided by
/// `acw-print`, not here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TargetsLock {
    schema_version: u32,
    targets: BTreeMap<String, serde_json::Value>,
}

/// `components.lock`: the bought components the project uses, by their
/// library ids, each with its whole spec (F-402). So the project rebuilds
/// without the library, and keeps its sizes when the library's change. What
/// a spec means is decided by `acw-rules`, not here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ComponentsLock {
    schema_version: u32,
    components: BTreeMap<String, serde_json::Value>,
}

/// `references.lock`: the files the project brought in, by their names in
/// `references/` (F-700, F-709).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReferencesLock {
    schema_version: u32,
    files: BTreeMap<String, ReferenceFile>,
}

/// `blueprints.json`: the images laid on a plane, by id (F-704).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BlueprintsFile {
    schema_version: u32,
    blueprints: BTreeMap<String, Blueprint>,
}

/// `skeleton.json`: the project's named planes, axes and points (F-117).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SkeletonFile {
    schema_version: u32,
    elements: BTreeMap<String, Element>,
}

/// `interfaces.json`: what two parts share where they meet (F-118).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct InterfacesFile {
    schema_version: u32,
    interfaces: BTreeMap<String, Interface>,
}

/// `assembly.json`: where each part stands, the joints between them (F-111)
/// and the cables between the bought ones (F-406).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AssemblyFile {
    schema_version: u32,
    placements: BTreeMap<String, Placement>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    joints: BTreeMap<String, MovingJoint>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    cables: BTreeMap<String, Cable>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    clearance_mm: Option<f64>,
}

/// What `assembly.json` holds.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Assembly {
    /// Where each part stands, by the place's id (F-111).
    pub placements: BTreeMap<String, Placement>,
    /// What moves between them, by the joint's name (F-111).
    pub joints: BTreeMap<String, MovingJoint>,
    /// Which components are connected, by the cable's name (F-406).
    pub cables: BTreeMap<String, Cable>,
    /// The air the user wants between the placed parts, in mm (F-112).
    pub clearance_mm: Option<f64>,
}

/// `plan.json`: the project plan (F-901, D-16). The plan is a field of its
/// own, not flattened: `flatten` would let an unknown field through, and the
/// next save would drop it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PlanFile {
    schema_version: u32,
    plan: ProjectPlan,
}

/// `layout.json`: the slots and the rules of the layout the project started
/// from (F-413). It is a field of its own, as the plan is in [`PlanFile`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LayoutFile {
    schema_version: u32,
    layout: Layout,
}

/// `decisions.json`: what the user decided for the whole project (F-212,
/// D-17).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DecisionsFile {
    schema_version: u32,
    decisions: Vec<Decision>,
}

/// `prices.json`: what the things on the shopping list cost (F-409). The
/// prices are a field of their own, as the plan is in [`PlanFile`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PricesFile {
    schema_version: u32,
    prices: Prices,
}

/// `plates.json`: which part lies where on which build plate (F-511).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PlatesFile {
    schema_version: u32,
    plates: Plates,
}

/// `variants.json`: the project's variants, and which one is open (F-114).
/// They are a field of their own, as the plan is in [`PlanFile`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct VariantsFile {
    schema_version: u32,
    variants: Variants,
}

/// A project folder, opened.
#[derive(Debug, Clone, PartialEq)]
pub struct Project {
    root: PathBuf,
    pub manifest: Manifest,
    pub params: Params,
}

impl Project {
    /// Make a new project in `root`, which must not exist or be empty. It
    /// has no manufacturing target yet.
    pub fn create(root: &Path, name: &str) -> Result<Self, Error> {
        Self::create_for(root, name, None)
    }

    /// [`Project::create`], made for `target`: its name and the values
    /// `targets.lock` pins (F-800, AD-13).
    pub fn create_for(
        root: &Path,
        name: &str,
        target: Option<(&str, serde_json::Value)>,
    ) -> Result<Self, Error> {
        if root.exists() {
            let mut entries = fs::read_dir(root).map_err(io(root))?;
            if entries.next().is_some() {
                return Err(Error::NotEmpty {
                    path: root.to_path_buf(),
                });
            }
        }
        let targets: BTreeMap<String, serde_json::Value> = target
            .into_iter()
            .map(|(name, values)| (name.to_string(), values))
            .collect();
        let project = Self {
            root: root.to_path_buf(),
            manifest: Manifest {
                schema_version: SCHEMA_VERSION,
                name: name.to_string(),
                units: "mm".into(),
                scale: 1.0,
                export_resolution: Resolution::Fine,
                target: targets.keys().next().cloned(),
            },
            params: Params {
                schema_version: SCHEMA_VERSION,
                parameters: BTreeMap::new(),
            },
        };
        project.check()?;
        fs::create_dir_all(root).map_err(io(root))?;
        project.make_folders()?;
        project.write_targets(targets)?;
        for file in [layout::INTENT, layout::PRINTS] {
            write_atomic(&root.join(file), "")?;
        }
        write_atomic(&root.join(layout::GITIGNORE), layout::GITIGNORE_TEXT)?;
        project.save()?;
        Ok(project)
    }

    /// Whether `root` holds a project. It only looks for the project's file,
    /// so one that is there may still fail to open.
    pub fn is_in(root: &Path) -> bool {
        root.join(layout::PROJECT).is_file()
    }

    /// Open the project in `root`, migrating older files (NF-22).
    pub fn open(root: &Path) -> Result<Self, Error> {
        Self::open_with(root, TOML_STEPS)
    }

    fn open_with(root: &Path, steps: &[Step]) -> Result<Self, Error> {
        let manifest_path = root.join(layout::PROJECT);
        if !Self::is_in(root) {
            return Err(Error::NotAProject {
                path: root.to_path_buf(),
            });
        }
        let (manifest_table, manifest_found) = load_table(&manifest_path, steps)?;
        let params_path = root.join(layout::PARAMS);
        let (params_table, params_found) = if params_path.is_file() {
            load_table(&params_path, steps)?
        } else {
            let mut t = toml::Table::new();
            t.insert(
                "schema_version".into(),
                toml::Value::Integer(i64::from(SCHEMA_VERSION)),
            );
            (t, SCHEMA_VERSION)
        };
        let manifest_old = manifest_found < SCHEMA_VERSION;
        let params_old = params_found < SCHEMA_VERSION;
        // Back up before anything is written (NF-22).
        if manifest_old {
            backup(root, layout::PROJECT, manifest_found)?;
        }
        if params_old {
            backup(root, layout::PARAMS, params_found)?;
        }
        let project = Self {
            root: root.to_path_buf(),
            manifest: typed(&manifest_path, manifest_table)?,
            params: typed(&params_path, params_table)?,
        };
        project.check()?;
        // The caches and the journal folder are safe to delete; make them again.
        project.make_folders()?;
        // Caches and the journal stay out of git, also in a project whose
        // .gitignore was lost. One that exists is the user's and is left
        // alone.
        let ignore = root.join(layout::GITIGNORE);
        if !ignore.exists() {
            write_atomic(&ignore, layout::GITIGNORE_TEXT)?;
        }
        if manifest_old || params_old {
            project.save()?;
        }
        Ok(project)
    }

    /// Write `project.toml` and `params.toml`. Each file is replaced
    /// whole, one after the other. The journal in the core covers a crash
    /// between the two (NF-08).
    pub fn save(&self) -> Result<(), Error> {
        self.check()?;
        let manifest = self.root.join(layout::PROJECT);
        write_atomic(&manifest, &to_toml(&manifest, &self.manifest)?)?;
        let params = self.root.join(layout::PARAMS);
        write_atomic(&params, &to_toml(&params, &self.params)?)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The ids of the parts in `parts/`, in order.
    pub fn part_ids(&self) -> Result<Vec<String>, Error> {
        let dir = self.root.join(layout::PARTS);
        let mut ids = Vec::new();
        for entry in fs::read_dir(&dir).map_err(io(&dir))? {
            let entry = entry.map_err(io(&dir))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(id) = name.strip_suffix(".feat.json")
                && layout::is_part_id(id)
            {
                ids.push(id.to_string());
            }
        }
        ids.sort();
        Ok(ids)
    }

    /// A part's feature graph, as JSON (Appendix B). Its schema is checked
    /// by the core, not here.
    pub fn read_part(&self, id: &str) -> Result<serde_json::Value, Error> {
        let path = self.part_path(id)?;
        from_json(&path, &read_text(&path)?)
    }

    /// Write a part's feature graph, pretty and with sorted keys. One that is
    /// the mirror image of another part is written as that link alone
    /// ([`acw_core::mirrored`]).
    pub fn write_part(&self, id: &str, graph: &serde_json::Value) -> Result<(), Error> {
        let path = self.part_path(id)?;
        let graph = acw_core::pieces::as_written(graph);
        write_atomic(&path, &to_json(&path, &*graph)?)
    }

    /// The manufacturing targets in `targets.lock`, by name (F-800). A
    /// project without the file has none. A target is an object under a
    /// name a part can name (Appendix B, section 2); what its values mean
    /// is not checked here.
    pub fn read_targets(&self) -> Result<BTreeMap<String, serde_json::Value>, Error> {
        let path = self.root.join(layout::TARGETS);
        let Some(lock) = read_versioned::<TargetsLock>(&path, SCHEMA_VERSION)? else {
            return Ok(BTreeMap::new());
        };
        let invalid = |message: String| Error::Invalid {
            path: path.clone(),
            message,
        };
        for (name, target) in &lock.targets {
            if !layout::is_name(name) {
                return Err(invalid(format!(
                    "{name:?} is not a target name: a lower-case letter, then a-z, 0-9 or _"
                )));
            }
            if !target.is_object() {
                return Err(invalid(format!("target {name:?} is not an object")));
            }
        }
        Ok(lock.targets)
    }

    /// Write `targets.lock`, pretty and with sorted keys.
    pub fn write_targets(&self, targets: BTreeMap<String, serde_json::Value>) -> Result<(), Error> {
        let path = self.root.join(layout::TARGETS);
        let lock = TargetsLock {
            schema_version: SCHEMA_VERSION,
            targets,
        };
        write_atomic(&path, &to_json(&path, &lock)?)
    }

    /// The components in `components.lock`, by their library ids (F-402). A
    /// project without the file has none.
    pub fn read_components(&self) -> Result<BTreeMap<String, serde_json::Value>, Error> {
        let path = self.root.join(layout::COMPONENTS);
        let lock = read_versioned::<ComponentsLock>(&path, SCHEMA_VERSION)?;
        Ok(lock.map(|lock| lock.components).unwrap_or_default())
    }

    /// Write `components.lock`, pretty and with sorted keys. A project gets
    /// the file with its first component.
    pub fn write_components(
        &self,
        components: BTreeMap<String, serde_json::Value>,
    ) -> Result<(), Error> {
        let path = self.root.join(layout::COMPONENTS);
        if components.is_empty() && !path.exists() {
            return Ok(());
        }
        let lock = ComponentsLock {
            schema_version: SCHEMA_VERSION,
            components,
        };
        write_atomic(&path, &to_json(&path, &lock)?)
    }

    /// What `references.lock` holds of each file the project brought in
    /// (F-700, F-709). A project without the file has none.
    pub fn read_references(&self) -> Result<BTreeMap<String, ReferenceFile>, Error> {
        let path = self.root.join(layout::REFERENCES_LOCK);
        let lock = read_versioned::<ReferencesLock>(&path, reference::SCHEMA_VERSION)?;
        Ok(lock.map(|lock| lock.files).unwrap_or_default())
    }

    /// Write `references.lock`, pretty and with sorted keys, and the list of
    /// the files git leaves out. A project gets them with its first file.
    pub fn write_references(&self, files: BTreeMap<String, ReferenceFile>) -> Result<(), Error> {
        let path = self.root.join(layout::REFERENCES_LOCK);
        if files.is_empty() && !path.exists() {
            return Ok(());
        }
        // Before the lock, so no moment has a file git may take that nobody
        // said may be passed on.
        let kept = crate::versions::references(&self.root);
        let listed = files.iter().map(|(file, record)| (file.as_str(), record));
        crate::references::write_ignore(&self.root, listed, &kept)?;
        let lock = ReferencesLock {
            schema_version: reference::SCHEMA_VERSION,
            files,
        };
        write_atomic(&path, &to_json(&path, &lock)?)
    }

    /// The blueprints in `blueprints.json`, by id (F-704). A project
    /// without the file has none.
    pub fn read_blueprints(&self) -> Result<BTreeMap<String, Blueprint>, Error> {
        let path = self.root.join(layout::BLUEPRINTS);
        let file = read_versioned::<BlueprintsFile>(&path, blueprint::SCHEMA_VERSION)?;
        Ok(file.map(|file| file.blueprints).unwrap_or_default())
    }

    /// Write `blueprints.json`, pretty and with sorted keys. A project gets
    /// the file with its first blueprint.
    pub fn write_blueprints(&self, blueprints: BTreeMap<String, Blueprint>) -> Result<(), Error> {
        let path = self.root.join(layout::BLUEPRINTS);
        if blueprints.is_empty() && !path.exists() {
            return Ok(());
        }
        let file = BlueprintsFile {
            schema_version: blueprint::SCHEMA_VERSION,
            blueprints,
        };
        write_atomic(&path, &to_json(&path, &file)?)
    }

    /// The skeleton in `skeleton.json`, by name (F-117). A project without
    /// the file, such as one from before it, has none.
    pub fn read_skeleton(&self) -> Result<BTreeMap<String, Element>, Error> {
        let path = self.root.join(layout::SKELETON);
        let file = read_versioned::<SkeletonFile>(&path, skeleton::SCHEMA_VERSION)?;
        Ok(file.map(|file| file.elements).unwrap_or_default())
    }

    /// Write `skeleton.json`, pretty and with sorted keys. A project gets
    /// the file with its first element.
    pub fn write_skeleton(&self, elements: BTreeMap<String, Element>) -> Result<(), Error> {
        let path = self.root.join(layout::SKELETON);
        if elements.is_empty() && !path.exists() {
            return Ok(());
        }
        let file = SkeletonFile {
            schema_version: skeleton::SCHEMA_VERSION,
            elements,
        };
        write_atomic(&path, &to_json(&path, &file)?)
    }

    /// The interfaces in `interfaces.json`, by name (F-118). A project
    /// without the file has none.
    pub fn read_interfaces(&self) -> Result<BTreeMap<String, Interface>, Error> {
        let path = self.root.join(layout::INTERFACES);
        let file = read_versioned::<InterfacesFile>(&path, interface::SCHEMA_VERSION)?;
        Ok(file.map(|file| file.interfaces).unwrap_or_default())
    }

    /// Write `interfaces.json`, pretty and with sorted keys. A project gets
    /// the file with its first interface.
    pub fn write_interfaces(&self, interfaces: BTreeMap<String, Interface>) -> Result<(), Error> {
        let path = self.root.join(layout::INTERFACES);
        if interfaces.is_empty() && !path.exists() {
            return Ok(());
        }
        let file = InterfacesFile {
            schema_version: interface::SCHEMA_VERSION,
            interfaces,
        };
        write_atomic(&path, &to_json(&path, &file)?)
    }

    /// What `assembly.json` holds: the placements by id, the joints and the
    /// cables by name, and the clearance between the parts (F-111, F-112,
    /// F-406). A project without the file has none.
    pub fn read_assembly(&self) -> Result<Assembly, Error> {
        let path = self.root.join(layout::ASSEMBLY);
        let file = read_versioned::<AssemblyFile>(&path, assembly::SCHEMA_VERSION)?;
        Ok(file
            .map(|file| Assembly {
                placements: file.placements,
                joints: file.joints,
                cables: file.cables,
                clearance_mm: file.clearance_mm,
            })
            .unwrap_or_default())
    }

    /// Write `assembly.json`, pretty and with sorted keys. A project gets
    /// the file once it has something to hold.
    pub fn write_assembly(&self, assembly: Assembly) -> Result<(), Error> {
        let path = self.root.join(layout::ASSEMBLY);
        if assembly == Assembly::default() && !path.exists() {
            return Ok(());
        }
        let file = AssemblyFile {
            schema_version: assembly::SCHEMA_VERSION,
            placements: assembly.placements,
            joints: assembly.joints,
            cables: assembly.cables,
            clearance_mm: assembly.clearance_mm,
        };
        write_atomic(&path, &to_json(&path, &file)?)
    }

    /// The project plan in `plan.json` (F-901). A project without the file
    /// has an empty one.
    pub fn read_plan(&self) -> Result<ProjectPlan, Error> {
        let path = self.root.join(layout::PLAN);
        let file = read_versioned::<PlanFile>(&path, project_plan::SCHEMA_VERSION)?;
        Ok(file.map(|file| file.plan).unwrap_or_default())
    }

    /// Write `plan.json`, pretty and with sorted keys. A project gets the
    /// file with its first entry.
    pub fn write_plan(&self, plan: ProjectPlan) -> Result<(), Error> {
        let path = self.root.join(layout::PLAN);
        if plan.is_empty() && !path.exists() {
            return Ok(());
        }
        let file = PlanFile {
            schema_version: project_plan::SCHEMA_VERSION,
            plan,
        };
        write_atomic(&path, &to_json(&path, &file)?)
    }

    /// The layout in `layout.json` (F-413). A project without the file has an
    /// empty one.
    pub fn read_layout(&self) -> Result<Layout, Error> {
        let path = self.root.join(layout::LAYOUT);
        let file = read_versioned::<LayoutFile>(&path, project_layout::SCHEMA_VERSION)?;
        Ok(file.map(|file| file.layout).unwrap_or_default())
    }

    /// Write `layout.json`, pretty and with sorted keys. A project gets the
    /// file when it starts from a layout.
    pub fn write_layout(&self, layout: Layout) -> Result<(), Error> {
        let path = self.root.join(layout::LAYOUT);
        if layout.is_empty() && !path.exists() {
            return Ok(());
        }
        let file = LayoutFile {
            schema_version: project_layout::SCHEMA_VERSION,
            layout,
        };
        write_atomic(&path, &to_json(&path, &file)?)
    }

    /// The decisions in `decisions.json`, oldest first (F-212). A project
    /// without the file has none.
    pub fn read_decisions(&self) -> Result<Vec<Decision>, Error> {
        let path = self.root.join(layout::DECISIONS);
        let file = read_versioned::<DecisionsFile>(&path, decisions::SCHEMA_VERSION)?;
        Ok(file.map(|file| file.decisions).unwrap_or_default())
    }

    /// Write `decisions.json`, pretty and with sorted keys. A project gets
    /// the file with its first decision.
    pub fn write_decisions(&self, decisions: Vec<Decision>) -> Result<(), Error> {
        let path = self.root.join(layout::DECISIONS);
        if decisions.is_empty() && !path.exists() {
            return Ok(());
        }
        let file = DecisionsFile {
            schema_version: decisions::SCHEMA_VERSION,
            decisions,
        };
        write_atomic(&path, &to_json(&path, &file)?)
    }

    /// The prices in `prices.json` (F-409). A project without the file has
    /// none.
    pub fn read_prices(&self) -> Result<Prices, Error> {
        let path = self.root.join(layout::PRICES);
        let file = read_versioned::<PricesFile>(&path, prices::SCHEMA_VERSION)?;
        Ok(file.map(|file| file.prices).unwrap_or_default())
    }

    /// Write `prices.json`, pretty and with sorted keys. A project gets the
    /// file with its first price.
    pub fn write_prices(&self, prices: Prices) -> Result<(), Error> {
        let path = self.root.join(layout::PRICES);
        if prices.is_empty() && !path.exists() {
            return Ok(());
        }
        let file = PricesFile {
            schema_version: prices::SCHEMA_VERSION,
            prices,
        };
        write_atomic(&path, &to_json(&path, &file)?)
    }

    /// The build plates in `plates.json` (F-511). A project without the file
    /// has none.
    pub fn read_plates(&self) -> Result<Plates, Error> {
        let path = self.root.join(layout::PLATES);
        let file = read_versioned::<PlatesFile>(&path, plates::SCHEMA_VERSION)?;
        Ok(file.map(|file| file.plates).unwrap_or_default())
    }

    /// Write `plates.json`, pretty. A project gets the file with its first
    /// plate.
    pub fn write_plates(&self, plates: Plates) -> Result<(), Error> {
        let path = self.root.join(layout::PLATES);
        if plates.is_empty() && !path.exists() {
            return Ok(());
        }
        let file = PlatesFile {
            schema_version: plates::SCHEMA_VERSION,
            plates,
        };
        write_atomic(&path, &to_json(&path, &file)?)
    }

    /// The project's variants in `variants.json` (F-114). A project without
    /// the file has none.
    pub fn read_variants(&self) -> Result<Variants, Error> {
        let path = self.root.join(layout::VARIANTS);
        let file = read_versioned::<VariantsFile>(&path, variants::SCHEMA_VERSION)?;
        Ok(file.map(|file| file.variants).unwrap_or_default())
    }

    /// Write `variants.json`, pretty and with sorted keys. A project gets the
    /// file with its first variant.
    pub fn write_variants(&self, variants: Variants) -> Result<(), Error> {
        let path = self.root.join(layout::VARIANTS);
        if variants.is_empty() && !path.exists() {
            return Ok(());
        }
        let file = VariantsFile {
            schema_version: variants::SCHEMA_VERSION,
            variants,
        };
        write_atomic(&path, &to_json(&path, &file)?)
    }

    /// Remove a part's feature graph and its generated script.
    pub fn remove_part(&self, id: &str) -> Result<(), Error> {
        let path = self.part_path(id)?;
        if path.is_file() {
            fs::remove_file(&path).map_err(io(&path))?;
        }
        let script = path.with_file_name(format!("{id}.py"));
        if script.is_file() {
            fs::remove_file(&script).map_err(io(&script))?;
        }
        Ok(())
    }

    fn part_path(&self, id: &str) -> Result<PathBuf, Error> {
        if !layout::is_part_id(id) {
            return Err(Error::Invalid {
                path: self.root.join(layout::PARTS),
                message: format!(
                    "{id:?} is not a part id: a lower-case letter, then a-z, 0-9 or _, \
                     at most {} characters, and not a name Windows reserves such as con or nul",
                    layout::MAX_PART_ID_LEN
                ),
            });
        }
        Ok(self.root.join(layout::part_file(id)))
    }

    fn make_folders(&self) -> Result<(), Error> {
        for folder in layout::FOLDERS {
            let path = self.root.join(folder);
            fs::create_dir_all(&path).map_err(io(&path))?;
        }
        Ok(())
    }

    fn check(&self) -> Result<(), Error> {
        let invalid = |file: &str, message: String| Error::Invalid {
            path: self.root.join(file),
            message,
        };
        let m = &self.manifest;
        if m.name.trim().is_empty() || m.name.contains('\n') {
            return Err(invalid(
                layout::PROJECT,
                "name must be one line of text".into(),
            ));
        }
        if m.units != "mm" {
            return Err(invalid(
                layout::PROJECT,
                format!(
                    "units {:?} is not supported; R1 works in mm (NF-21)",
                    m.units
                ),
            ));
        }
        if !reference::SCALES.contains(&m.scale) {
            return Err(invalid(
                layout::PROJECT,
                format!("scale {} must be 0.001 to 100", m.scale),
            ));
        }
        if m.schema_version != SCHEMA_VERSION || self.params.schema_version != SCHEMA_VERSION {
            return Err(invalid(
                layout::PROJECT,
                "schema versions are out of step".into(),
            ));
        }
        if let Some(target) = &m.target
            && !layout::is_name(target)
        {
            return Err(invalid(
                layout::PROJECT,
                format!("{target:?} is not a target name: a lower-case letter, then a-z, 0-9 or _"),
            ));
        }
        for name in self.params.parameters.keys() {
            if !layout::is_name(name) {
                return Err(invalid(
                    layout::PARAMS,
                    format!(
                        "{name:?} is not a parameter name: a lower-case letter, then a-z, 0-9 or _"
                    ),
                ));
            }
        }
        Ok(())
    }
}

/// A JSON project file of schema version `supported`, or `None` when the
/// project has no such file. The version comes first: a newer file may hold
/// fields this app does not know (NF-22).
pub(crate) fn read_versioned<T: DeserializeOwned>(
    path: &Path,
    supported: u32,
) -> Result<Option<T>, Error> {
    if !path.is_file() {
        return Ok(None);
    }
    let file: serde_json::Value = from_json(path, &read_text(path)?)?;
    let found = file
        .get("schema_version")
        .and_then(serde_json::Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .ok_or_else(|| Error::Invalid {
            path: path.to_path_buf(),
            message: "schema_version is missing or not a whole number".into(),
        })?;
    if found != supported {
        return Err(Error::UnsupportedVersion {
            path: path.to_path_buf(),
            found,
            supported,
        });
    }
    serde_json::from_value(file)
        .map(Some)
        .map_err(|e| Error::Json {
            path: path.to_path_buf(),
            message: e.to_string(),
        })
}

/// Read a TOML file and bring it to [`SCHEMA_VERSION`]. Returns the table
/// and the version the file had.
fn load_table(path: &Path, steps: &[Step]) -> Result<(toml::Table, u32), Error> {
    let table: toml::Table = from_toml(path, &read_text(path)?)?;
    let found = version_of(path, &table)?;
    let (table, _) = migrate(path, table, SCHEMA_VERSION, steps)?;
    Ok((table, found))
}

fn typed<T: DeserializeOwned>(path: &Path, table: toml::Table) -> Result<T, Error> {
    table.try_into().map_err(|e: toml::de::Error| Error::Toml {
        path: path.to_path_buf(),
        message: e.to_string(),
    })
}

/// Copy a file a migration will rewrite to `.acw/backup/`, as
/// `<file>.v<version>.bak`, or `<file>.v<version>.<n>.bak` when a different
/// file of that version is already backed up there, for example from another
/// git branch. A backup is never overwritten, and the same content is kept
/// only once.
fn backup(root: &Path, file: &str, version: u32) -> Result<(), Error> {
    let dir = root.join(layout::ACW).join(layout::BACKUP);
    fs::create_dir_all(&dir).map_err(io(&dir))?;
    let from = root.join(file);
    let content = fs::read(&from).map_err(io(&from))?;
    for n in 1u32.. {
        let name = if n == 1 {
            format!("{file}.v{version}.bak")
        } else {
            format!("{file}.v{version}.{n}.bak")
        };
        let to = dir.join(name);
        if !to.exists() {
            return write_atomic_bytes(&to, &content);
        }
        if fs::read(&to).map_err(io(&to))? == content {
            return Ok(());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rename_title(mut t: toml::Table) -> Result<toml::Table, String> {
        if let Some(title) = t.remove("title") {
            t.insert("name".into(), title);
        }
        Ok(t)
    }

    const FROM_ZERO: &[Step] = &[Step {
        from: 0,
        run: rename_title,
    }];

    #[test]
    fn an_older_project_is_backed_up_then_migrated_and_saved() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("car");
        Project::create(&root, "car").unwrap();
        let old = "schema_version = 0\ntitle = \"old car\"\nunits = \"mm\"\n";
        fs::write(root.join(layout::PROJECT), old).unwrap();

        let project = Project::open_with(&root, FROM_ZERO).unwrap();
        assert_eq!(project.manifest.name, "old car");
        assert_eq!(project.manifest.schema_version, SCHEMA_VERSION);
        let backup = fs::read_to_string(root.join(".acw/backup/project.toml.v0.bak")).unwrap();
        assert_eq!(backup, old);
        let saved = fs::read_to_string(root.join(layout::PROJECT)).unwrap();
        assert!(saved.contains("name = \"old car\""), "{saved}");
        assert!(saved.starts_with("schema_version = 1\n"), "{saved}");
        // params.toml was current, so it was neither backed up nor changed.
        assert!(!root.join(".acw/backup/params.toml.v0.bak").exists());

        // A different file of the same version, say from another branch,
        // gets its own backup; the first one is kept.
        let other = old.replace("old", "other");
        fs::write(root.join(layout::PROJECT), &other).unwrap();
        Project::open_with(&root, FROM_ZERO).unwrap();
        let first = fs::read_to_string(root.join(".acw/backup/project.toml.v0.bak")).unwrap();
        assert_eq!(first, old);
        let second = fs::read_to_string(root.join(".acw/backup/project.toml.v0.2.bak")).unwrap();
        assert_eq!(second, other);

        // The same file again is not backed up twice.
        fs::write(root.join(layout::PROJECT), &other).unwrap();
        Project::open_with(&root, FROM_ZERO).unwrap();
        assert!(!root.join(".acw/backup/project.toml.v0.3.bak").exists());
    }

    #[test]
    fn a_failed_migration_writes_nothing() {
        fn fails(_: toml::Table) -> Result<toml::Table, String> {
            Err("no rule for this".into())
        }
        const BROKEN: &[Step] = &[Step {
            from: 0,
            run: fails,
        }];
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("car");
        Project::create(&root, "car").unwrap();
        let old = "schema_version = 0\nname = \"car\"\nunits = \"mm\"\n";
        fs::write(root.join(layout::PROJECT), old).unwrap();

        let err = Project::open_with(&root, BROKEN).unwrap_err().to_string();
        assert!(
            err.contains("migrating from schema version 0: no rule for this"),
            "{err}"
        );
        assert_eq!(fs::read_to_string(root.join(layout::PROJECT)).unwrap(), old);
        assert!(!root.join(".acw/backup").exists());
    }
}
