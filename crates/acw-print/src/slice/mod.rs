//! A part sliced on the command line, for its time and filament (F-510).
//!
//! [`Job::new`] looks up the slicer's own presets for the printer, the
//! layer height and the filament a part is made for, and writes them out as
//! the files its command line takes. [`Job::command`] is the command, and
//! [`Job::read`] reads the G-code it leaves. The caller runs the command,
//! with a time limit: this module starts nothing.
//!
//! The numbers are to be those the slicer's window shows for the same
//! settings, so everything the target does not say comes from the slicer's
//! presets, as the user has them:
//!
//! - The printer is the preset with the printer's name and nozzle, or the
//!   one an imported printer came from.
//! - The print settings are the ones that preset names as its default. The
//!   target's layer height, walls and infill go over them where it pins
//!   any (D-07).
//! - The filament is the one the material's values were taken from, or the
//!   slicer's generic one of the same kind.
//!
//! The slicer runs as a program of its own (NF-25). Nothing here prints or
//! opens a window (F-810), and the G-code is read for its numbers and then
//! deleted by the caller. The user's own scripts and the address of their
//! printer stay out of the job ([`may_travel`]).
//!
//! A job that the user is about to print ([`Job::to_print`]) also has the
//! slicer pack the plate into a file for Bambu Connect ([`Job::pack`]).
//!
//! - [`presets`]: a preset with all it takes from its parents.
//! - [`gcode`]: the time and the filament in a G-code file.
//! - [`path`]: the way of the nozzle in it, for a picture.
//! - [`pack`]: the file for Bambu Connect.
//! - [`supports`]: supports where the app's checks ask for them.

mod gcode;
mod pack;
mod path;
mod presets;
mod supports;

use std::ffi::OsString;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::open::{Installed, Program, SlicerApp};
use crate::profile::PrintDefaults;
use crate::slicer::cache::MODEL_ID;
use crate::slicer::orca::{conf, string, texts, user_folder};
use crate::slicer::{Places, read_text};
use crate::target::Target;
use presets::{Full, Kind, Presets, Settings};

pub use path::{Feature, Stretch};
pub use supports::support_angle_deg;

/// What a slicer worked out for a part.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Sliced {
    /// The whole print, with what the printer does before the first layer,
    /// in seconds.
    pub time_s: u64,
    /// The filament it takes, support included.
    pub grams: f64,
    /// The support alone. Zero when it is sliced without.
    pub support_grams: f64,
    pub support_cm3: f64,
}

/// The presets a part is sliced with, by the names the slicer gives them.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Profile {
    pub slicer: SlicerApp,
    pub printer: String,
    /// The print settings, which Bambu Studio and OrcaSlicer call the
    /// process.
    pub process: String,
    pub filament: String,
    pub layer_height_mm: f64,
    /// Whether some values of the target took the place of the presets'.
    pub adjusted: bool,
    /// The threshold angle its supports are made with, in degrees from the
    /// level. `None` when it is sliced without supports.
    pub support_angle_deg: Option<f64>,
}

/// Why a slicer cannot slice for a target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Unsuited {
    /// The app does not know the program, so it does not know its options.
    Unknown,
    /// It has no presets yet: it was never started.
    NoPresets,
    /// It has no preset for the printer and its nozzle.
    Printer,
    /// It has no filament for the material that this printer takes.
    Filament,
    /// Its presets do not read.
    Unreadable { detail: String },
    /// It writes no file that Bambu Connect takes.
    NotForConnect,
}

impl fmt::Display for Unsuited {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown => write!(f, "the app does not know this slicer's command line"),
            Self::NoPresets => write!(f, "it has no presets yet: it was never started"),
            Self::Printer => write!(f, "it has no preset for the printer and its nozzle"),
            Self::Filament => write!(f, "it has no filament for the material on this printer"),
            Self::Unreadable { detail } => write!(f, "its presets do not read: {detail}"),
            Self::NotForConnect => write!(f, "it writes no file that Bambu Connect takes"),
        }
    }
}

/// A part's slicing: the settings, ready for the slicer's command line.
#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    pub profile: Profile,
    /// The settings files, by name.
    files: Vec<(&'static str, String)>,
    filament: gcode::Filament,
    /// What Bambu Lab calls the printer's model, where the slicer knows it.
    model: Option<String>,
    /// Whether the slicer packs the plate for Bambu Connect too.
    packs: bool,
}

/// The settings files of Bambu Studio and OrcaSlicer, and PrusaSlicer's.
const MACHINE: &str = "machine.json";
const PROCESS: &str = "process.json";
const FILAMENT: &str = "filament.json";
const CONFIG: &str = "config.ini";
/// Where the slicer writes, in the job's folder.
const OUT: &str = "out";
/// The G-code there, as Bambu Studio and OrcaSlicer call that of the first
/// plate.
const GCODE: &str = "plate_1.gcode";
/// The plate there as Bambu Connect takes it. The slicer puts it into its
/// output folder itself.
const PACKED: &str = "plate.gcode.3mf";
/// The part's 3MF in the job's folder, which the caller puts there.
pub const PART: &str = "part.3mf";
/// A settings folder of its own, so the user's is never touched.
const DATA: &str = "data";

/// The id Bambu Lab's presets have in Bambu Studio and OrcaSlicer: the
/// built-in printers are Bambu Lab's.
const BAMBU_LAB: &str = "BBL";

impl Job {
    /// The job for a part made for `target` in the slicer `installed`,
    /// whose settings are in `places`. `supports` turns them on, at the least
    /// from that threshold angle on ([`support_angle_deg`]).
    ///
    /// It reads the slicer's preset files, so it never runs on the async
    /// runtime.
    pub fn new(
        installed: &Installed,
        places: &Places,
        target: &Target,
        supports: Option<u32>,
    ) -> Result<Self, Unsuited> {
        let app = installed.app.ok_or(Unsuited::Unknown)?;
        let printer = match &target.printer.imported {
            Some(imported) => imported.preset.clone(),
            None => format!(
                "{} {} nozzle",
                target.printer.name, target.nozzle.diameter_mm
            ),
        };
        match app {
            SlicerApp::BambuStudio | SlicerApp::OrcaSlicer => {
                let presets = bambu_presets(app, &installed.program, places, &printer)?;
                Self::of_json(app, &presets, &printer, target, supports)
            }
            SlicerApp::PrusaSlicer => {
                let folder =
                    settings_folder(app, &installed.program, places).ok_or(Unsuited::NoPresets)?;
                let presets = Presets::of_ini(&folder, &printer)?;
                Self::of_ini(&presets, &printer, target, supports)
            }
        }
    }

    fn of_json(
        app: SlicerApp,
        presets: &Presets,
        printer: &str,
        target: &Target,
        supports: Option<u32>,
    ) -> Result<Self, Unsuited> {
        let machine = presets
            .full(Kind::Printer, printer)
            .ok_or(Unsuited::Printer)??;
        let mut process = default_process(presets, &machine)?;
        let (mut filament, named) = json_filament(presets, &machine, target)?;

        let adjusted = target
            .print_defaults()
            .is_some_and(|defaults| take_defaults(&mut process.settings, defaults));
        let on = if supports.is_some() { "1" } else { "0" };
        process.settings.insert("enable_support".into(), on.into());
        let support_angle_deg =
            supports.map(|least| supports::BAMBU.reach(&mut process.settings, least));
        // A preset may leave each support to be painted on by hand.
        let kind = string(process.settings.get("support_type").unwrap_or(&Value::Null));
        if kind.ends_with("(manual)") {
            let auto = kind.replace("(manual)", "(auto)");
            process.settings.insert("support_type".into(), auto.into());
        }
        // The plate is a choice of the project and no part of a preset. The
        // command line takes the cool plate for granted, which some
        // filaments must not go on.
        let plate = bed_type(&target.plate)
            .map(Value::from)
            .or_else(|| machine.settings.get("default_bed_type").cloned())
            .unwrap_or_else(|| "High Temp Plate".into());
        process.settings.insert("curr_bed_type".into(), plate);

        if let Some(density) = own_density(target, named) {
            let density: Value = vec![density.to_string()].into();
            filament.settings.insert("filament_density".into(), density);
        }
        let model = machine.settings.get("printer_model").map(string);
        let model = model
            .and_then(|model| presets.full(Kind::Model, model)?.ok())
            .and_then(|model| Some(string(model.settings.get(MODEL_ID)?).to_string()))
            .filter(|id| !id.is_empty());
        Ok(Self {
            model,
            packs: false,
            profile: Profile {
                slicer: app,
                printer: machine.name.clone(),
                process: process.name.clone(),
                filament: filament.name.clone(),
                layer_height_mm: number(&process.settings, "layer_height").unwrap_or_default(),
                adjusted,
                support_angle_deg,
            },
            filament: gcode::Filament::of(&filament.settings),
            files: vec![
                (MACHINE, json_file("machine", &machine)),
                (PROCESS, json_file("process", &process)),
                (FILAMENT, json_file("filament", &filament)),
            ],
        })
    }

    fn of_ini(
        presets: &Presets,
        printer: &str,
        target: &Target,
        supports: Option<u32>,
    ) -> Result<Self, Unsuited> {
        let machine = presets
            .full(Kind::Printer, printer)
            .ok_or(Unsuited::Printer)??;
        let process = default_process(presets, &machine)?;
        let (filament, named) = ini_filament(presets, &machine, target)?;
        let mut settings = machine.settings.clone();
        settings.extend(process.settings.clone());
        settings.extend(filament.settings.clone());
        // Conditions on presets, which a full configuration does not need.
        settings.retain(|key, _| !key.starts_with("compatible_") && !key.starts_with("default_"));
        settings.retain(|key, _| may_travel(key));
        let on = if supports.is_some() { "1" } else { "0" };
        settings.insert("support_material".into(), on.into());
        settings.insert("support_material_auto".into(), "1".into());
        let support_angle_deg = supports.map(|least| supports::PRUSA.reach(&mut settings, least));
        // Newer printers of Prusa's take a packed file by default.
        settings.insert("binary_gcode".into(), "0".into());
        if let Some(density) = own_density(target, named) {
            settings.insert("filament_density".into(), density.to_string().into());
        }
        let text: String = settings
            .iter()
            .map(|(key, value)| format!("{key} = {}\n", string(value)))
            .collect();
        Ok(Self {
            model: None,
            packs: false,
            profile: Profile {
                slicer: SlicerApp::PrusaSlicer,
                printer: machine.name,
                process: process.name,
                filament: filament.name,
                layer_height_mm: number(&settings, "layer_height").unwrap_or_default(),
                adjusted: false,
                support_angle_deg,
            },
            filament: gcode::Filament::of(&settings),
            files: vec![(CONFIG, text)],
        })
    }

    /// The job with a file for Bambu Connect ([`Job::pack`]), for a plate the
    /// user is about to print (F-807).
    pub fn to_print(self) -> Result<Self, Unsuited> {
        if !self.profile.slicer.packs_for_connect() {
            return Err(Unsuited::NotForConnect);
        }
        Ok(Self {
            packs: true,
            ..self
        })
    }

    /// Writes the settings files to `folder`, which is the job's own.
    pub fn write(&self, folder: &Path) -> io::Result<()> {
        for made in [OUT, DATA] {
            std::fs::create_dir_all(folder.join(made))?;
        }
        for (name, text) in &self.files {
            std::fs::write(folder.join(name), text)?;
        }
        Ok(())
    }

    /// The command that slices the 3MF file [`PART`] in `folder`, an
    /// absolute path, with the settings there. It runs in that folder and
    /// names each file from there: Bambu Studio and OrcaSlicer split their
    /// list of settings files at each `;`, which a folder's name may hold.
    /// No shell reads it.
    ///
    /// Each program is told to leave everything where the file has it: from
    /// the command line it arranges the plate anew else, and a plate of
    /// several parts would be sliced in another place than it prints (F-511).
    pub fn command(&self, program: &Program, folder: &Path) -> Command {
        let settings = format!("{MACHINE};{PROCESS}");
        let gcode = format!("{OUT}/{GCODE}");
        // Without the model's triangles, which the printer does not need.
        let pack: &[&str] = if self.packs {
            &["--export-3mf", PACKED, "--min-save"]
        } else {
            &[]
        };
        let args: &[&str] = match self.profile.slicer {
            SlicerApp::BambuStudio | SlicerApp::OrcaSlicer => &[
                "--debug",
                "1",
                "--slice",
                "0",
                "--arrange",
                "0",
                "--datadir",
                DATA,
                "--load-settings",
                &settings,
                "--load-filaments",
                FILAMENT,
                "--outputdir",
                OUT,
            ],
            SlicerApp::PrusaSlicer => &[
                "--export-gcode",
                "--dont-arrange",
                "--datadir",
                DATA,
                "--load",
                CONFIG,
                "--output",
                &gcode,
            ],
        };
        program.slicing(&[args, pack, &[PART]].concat(), folder)
    }

    /// The numbers in the G-code the command left in `folder`, or why there
    /// are none, in the slicer's own words where it gives any.
    pub fn read(&self, folder: &Path) -> Result<Sliced, String> {
        let out = folder.join(OUT);
        if let Some(complaint) = complaint(&out) {
            return Err(complaint);
        }
        gcode::read(gcode_in(folder)?, &self.filament)
    }

    /// Puts the plate that the command packed in `folder` to `to`, as Bambu
    /// Connect takes it, and answers what the slicer warns of, by the names
    /// it gives its warnings, such as `bed_temperature_too_high_than_filament`.
    /// It comes after [`Job::read`], which says whether slicing worked.
    pub fn pack(&self, folder: &Path, to: &Path) -> Result<Vec<String>, String> {
        let packed = std::fs::File::open(folder.join(OUT).join(PACKED))
            .map_err(|_| "it wrote no file with the plate".to_string())?;
        let to = std::fs::File::create(to)
            .map_err(|err| format!("the file with the plate was not written: {}", err.kind()))?;
        pack::pack(
            io::BufReader::new(packed),
            io::BufWriter::new(to),
            self.model.as_deref(),
        )
    }

    /// Tells `each` printed stretch of the G-code in `folder` that can be
    /// seen from outside, in the order they print.
    pub fn stretches(&self, folder: &Path, each: impl FnMut(Stretch)) -> Result<(), String> {
        path::read(gcode_in(folder)?, each)
    }
}

/// The G-code the command left in `folder`.
fn gcode_in(folder: &Path) -> Result<io::BufReader<std::fs::File>, String> {
    std::fs::File::open(folder.join(OUT).join(GCODE))
        .map(io::BufReader::new)
        .map_err(|_| "it wrote no G-code".to_string())
}

/// What Bambu Studio or OrcaSlicer says went wrong, in the file it leaves
/// beside the G-code. Its sentences are fixed and name no path (NF-13).
fn complaint(out: &Path) -> Option<String> {
    let text = read_text(&out.join("result.json")).ok()?;
    let result: Value = serde_json::from_str(&text).ok()?;
    if result["return_code"].as_i64()? == 0 {
        return None;
    }
    let said = string(&result["error_string"]).trim();
    Some(match said {
        "" => "it does not say why".to_string(),
        said => said.to_string(),
    })
}

/// The presets of Bambu Studio or OrcaSlicer for the printer preset
/// `printer`: those in its settings folder, as its window uses them, else
/// those the program came with.
fn bambu_presets(
    app: SlicerApp,
    program: &Program,
    places: &Places,
    printer: &str,
) -> Result<Presets, Unsuited> {
    let settings = settings_folder(app, program, places);
    let users = settings.as_ref().map(|folder| {
        let conf = read_text(&folder.join(settings_file(app)))
            .and_then(|text| conf(&text))
            .unwrap_or_default();
        let name = user_folder(string(&conf["app"]["preset_folder"]));
        folder.join("user").join(name)
    });
    let folders: Vec<PathBuf> = settings
        .iter()
        .map(|folder| folder.join("system"))
        .chain(shipped_presets(program))
        .collect();
    Presets::of_json(
        users.as_deref().unwrap_or(Path::new("")),
        &folders,
        BAMBU_LAB,
        printer,
    )
}

/// The name of the slicer's settings file.
fn settings_file(app: SlicerApp) -> &'static str {
    match app {
        SlicerApp::BambuStudio => "BambuStudio.conf",
        SlicerApp::OrcaSlicer => "OrcaSlicer.conf",
        SlicerApp::PrusaSlicer => "PrusaSlicer.ini",
    }
}

/// The settings folder of the slicer that `program` starts. `None` when it
/// was never started.
fn settings_folder(app: SlicerApp, program: &Program, places: &Places) -> Option<PathBuf> {
    let file = settings_file(app);
    let name = file.split('.').next().unwrap_or(file);
    let folders = match program {
        Program::File(_) => places.config.iter().map(|c| c.join(name)).collect(),
        Program::Flatpak { app, .. } => places.of_flatpaks(&[app], name),
    };
    folders
        .into_iter()
        .find(|folder| folder.join(file).is_file())
}

/// Where the presets the program came with may be: beside it on Windows,
/// and one folder up on Linux.
fn shipped_presets(program: &Program) -> Vec<PathBuf> {
    let Program::File(program) = program else {
        return Vec::new();
    };
    program
        .ancestors()
        .skip(1)
        .take(2)
        .map(|folder| folder.join("resources").join("profiles"))
        .collect()
}

/// The print settings the printer's preset names as its default.
fn default_process(presets: &Presets, machine: &Full) -> Result<Full, Unsuited> {
    let name = machine
        .settings
        .get("default_print_profile")
        .map(string)
        .unwrap_or_default();
    presets
        .full(Kind::Process, name)
        .ok_or_else(|| Unsuited::Unreadable {
            detail: format!("the printer's default print settings {name:?} are not there"),
        })?
}

/// Puts the target's print settings over those of the preset, and says
/// whether any was another.
fn take_defaults(settings: &mut Settings, defaults: &PrintDefaults) -> bool {
    let count = |n: u32| n.to_string();
    let wanted = [
        (
            "layer_height",
            defaults.layer_height_mm,
            defaults.layer_height_mm.to_string(),
        ),
        (
            "wall_loops",
            defaults.wall_loops.into(),
            count(defaults.wall_loops),
        ),
        (
            "top_shell_layers",
            defaults.top_shell_layers.into(),
            count(defaults.top_shell_layers),
        ),
        (
            "bottom_shell_layers",
            defaults.bottom_shell_layers.into(),
            count(defaults.bottom_shell_layers),
        ),
        (
            "sparse_infill_density",
            defaults.sparse_infill_pct,
            format!("{}%", defaults.sparse_infill_pct),
        ),
    ];
    let mut adjusted = false;
    for (key, value, text) in wanted {
        if number(settings, key).is_none_or(|own| (own - value).abs() > 1e-6) {
            settings.insert(key.into(), text.into());
            adjusted = true;
        }
    }
    adjusted
}

/// The number a setting starts with: `0.2`, `15%`, or the first of a list.
fn number(settings: &Settings, key: &str) -> Option<f64> {
    let text = texts(settings.get(key)?).into_iter().next()?;
    let first = text.split(',').next()?.trim().trim_end_matches('%');
    first.parse().ok().filter(|n: &f64| n.is_finite())
}

/// What the slicers call the material, such as `PA-CF`: that of the
/// built-in material it is, or was copied from.
fn filament_kind(target: &Target) -> String {
    target.material.fit_key().to_uppercase()
}

/// The density to slice with, when it is not the filament preset's: that of
/// a material the user measured, or of one the slicer has no filament for.
fn own_density(target: &Target, named: bool) -> Option<f64> {
    let density = &target.material.density;
    (density.cite.is_empty() || !named).then_some(density.g_per_cm3)
}

/// The filament for the target's material that goes on the printer, and
/// whether it is the one the material's values were taken from.
fn json_filament(
    presets: &Presets,
    machine: &Full,
    target: &Target,
) -> Result<(Full, bool), Unsuited> {
    let names = presets.names(Kind::Filament);
    let generic = format!("Generic {}", filament_kind(target));
    // A filament's presets differ by what follows an `@`, such as
    // `Bambu PLA Basic @BBL X1C`.
    let of = |filament: &str| {
        let filament = filament.to_string();
        let names: Vec<&str> = names
            .iter()
            .copied()
            .filter(|name| name.split(" @").next() == Some(filament.as_str()))
            .collect();
        names
    };
    for (filament, named) in [(target.material.based_on.as_str(), true), (&generic, false)] {
        // One for every printer is the last resort, as in the slicers.
        let mut for_any = None;
        for name in of(filament) {
            if !presets.is_offered(Kind::Filament, name) {
                continue;
            }
            let Some(Ok(full)) = presets.full(Kind::Filament, name) else {
                continue;
            };
            let printers = full
                .settings
                .get("compatible_printers")
                .map(texts)
                .unwrap_or_default();
            if printers.contains(&machine.system) {
                return Ok((full, named));
            }
            if printers.iter().all(String::is_empty) {
                for_any.get_or_insert(full);
            }
        }
        if let Some(full) = for_any {
            return Ok((full, named));
        }
    }
    Err(Unsuited::Filament)
}

/// As [`json_filament`], for PrusaSlicer. It says which printers a filament
/// is for with a condition only it can work out, but names the ones of a
/// printer alike: the printer's default filament `Prusament PLA @PG 0.6`
/// says what the others end with, or with less of it: `@PG`, or nothing.
fn ini_filament(
    presets: &Presets,
    machine: &Full,
    target: &Target,
) -> Result<(Full, bool), Unsuited> {
    let default = machine
        .settings
        .get("default_filament_profile")
        .map(string)
        .unwrap_or_default()
        .trim_matches('"');
    let mut endings = vec![""];
    if let Some(at) = default.find(" @") {
        let whole = &default[at..];
        endings.push(whole);
        endings.extend(whole.rmatch_indices(' ').map(|(space, _)| &whole[..space]));
        endings.sort_by_key(|ending| std::cmp::Reverse(ending.len()));
        endings.dedup();
    }
    let kind = filament_kind(target);
    // The ones it has no generic filament for come from Prusa itself.
    let generic = match kind.as_str() {
        "TPU" => "Generic FLEX".to_string(),
        "ASA" => "Prusament ASA".to_string(),
        "PA-CF" => "Prusament PA11 Carbon Fiber".to_string(),
        _ => format!("Generic {kind}"),
    };
    for (filament, named) in [(target.material.based_on.as_str(), true), (&generic, false)] {
        for ending in &endings {
            if let Some(full) = presets.full(Kind::Filament, &format!("{filament}{ending}")) {
                return Ok((full?, named));
            }
        }
    }
    Err(Unsuited::Filament)
}

/// What Bambu Studio and OrcaSlicer call one of the app's plates.
fn bed_type(plate: &str) -> Option<&'static str> {
    Some(match plate {
        "textured_pei" => "Textured PEI Plate",
        "cool" => "Cool Plate",
        "engineering" => "Engineering Plate",
        "high_temperature" => "High Temp Plate",
        "cool_supertack" => "Supertack Plate",
        _ => return None,
    })
}

/// Whether the setting `key` goes into a job. Two kinds do not, and neither
/// changes a number:
///
/// - The scripts the user has run on each G-code. PrusaSlicer's command line
///   runs them too, and many send the file to a printer, so the app would do
///   that by itself after each change of a part (F-810). Its version 2.7
///   asks first, and slices nothing without an answer.
/// - The address of the user's printer and the key or password for it, which
///   go into no file of the app's (NF-13).
fn may_travel(key: &str) -> bool {
    key != "post_process" && !key.starts_with("print_host") && !key.starts_with("printhost_")
}

/// A preset's file for the command line. It says that it builds on nothing,
/// since it holds everything, and has the vendor's name, which the presets
/// for the printer check.
fn json_file(kind: &str, preset: &Full) -> String {
    let settings = preset.settings.clone().into_iter();
    let mut fields: Map<String, Value> = settings.filter(|(key, _)| may_travel(key)).collect();
    for (key, value) in [
        ("type", kind),
        ("name", &preset.system),
        ("from", "system"),
        ("inherits", ""),
    ] {
        fields.insert(key.into(), json!(value));
    }
    Value::from(fields).to_string()
}

impl Program {
    /// The command that starts the slicer in `folder` with `args` and no
    /// window. A Flatpak app must be let into the folder.
    fn slicing(&self, args: &[&str], folder: &Path) -> Command {
        let mut command = match self {
            Self::File(program) => Command::new(program),
            Self::Flatpak { flatpak, app } => {
                let mut command = Command::new(flatpak);
                command.arg("run");
                for option in ["--filesystem=", "--cwd="] {
                    let mut option = OsString::from(option);
                    option.push(folder);
                    command.arg(option);
                }
                command.arg(app);
                command
            }
        };
        command.args(args).current_dir(folder);
        command
    }
}
