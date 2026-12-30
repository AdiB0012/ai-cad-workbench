//! The slicer programs on this computer, and how one is started with a
//! part's file (F-509, spec section 4.8).
//!
//! A slicer is a program of its own: the app never links, ships or
//! installs one (NF-25). [`find`] looks where the slicers install
//! themselves; [`Installed::picked`] takes a program the user pointed at.
//! [`Program::command`] then starts it with the file's path as one
//! argument. No shell reads that path, so a space, a quote or an umlaut in
//! it stays part of the path.
//!
//! Each slicer opens its window with a file named on its command line and
//! no option: Bambu Studio, OrcaSlicer and PrusaSlicer all start their
//! window when no option asks them for more. None of them slices or prints
//! by it (F-810).

use std::env;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::profile::imported_label;

/// A slicer the app knows how to find and to start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SlicerApp {
    BambuStudio,
    OrcaSlicer,
    PrusaSlicer,
}

impl SlicerApp {
    /// Every slicer, the one to use first when several are installed: the
    /// built-in printers are Bambu Lab's.
    pub const ALL: [Self; 3] = [Self::BambuStudio, Self::OrcaSlicer, Self::PrusaSlicer];

    /// The slicer's own name, as it writes it.
    pub fn name(self) -> &'static str {
        match self {
            Self::BambuStudio => "Bambu Studio",
            Self::OrcaSlicer => "OrcaSlicer",
            Self::PrusaSlicer => "PrusaSlicer",
        }
    }

    /// Whether it writes a sliced plate as Bambu Connect takes it (F-807).
    pub fn packs_for_connect(self) -> bool {
        match self {
            Self::BambuStudio | Self::OrcaSlicer => true,
            Self::PrusaSlicer => false,
        }
    }

    /// Where its Windows installer puts it, under the Program Files folder.
    fn installs_to(self) -> &'static [&'static str] {
        match self {
            Self::BambuStudio => &["Bambu Studio/bambu-studio.exe"],
            Self::OrcaSlicer => &["OrcaSlicer/orca-slicer.exe"],
            Self::PrusaSlicer => &[
                "Prusa3D/PrusaSlicer/prusa-slicer.exe",
                "PrusaSlicer/prusa-slicer.exe",
            ],
        }
    }

    /// The commands its packages give it on the search path.
    fn commands(self) -> &'static [&'static str] {
        match self {
            Self::BambuStudio => &["bambu-studio"],
            Self::OrcaSlicer => &["orca-slicer"],
            Self::PrusaSlicer => &["prusa-slicer", "PrusaSlicer"],
        }
    }

    /// The ids of its Flatpaks, the current one first.
    fn flatpaks(self) -> &'static [&'static str] {
        match self {
            Self::BambuStudio => &["com.bambulab.BambuStudio"],
            Self::OrcaSlicer => &[
                "com.orcaslicer.OrcaSlicer",
                "io.github.softfever.OrcaSlicer",
            ],
            Self::PrusaSlicer => &["com.prusa3d.PrusaSlicer"],
        }
    }

    /// The slicer a program file is, by its name, such as
    /// `OrcaSlicer_Linux_AppImage_V2.3.1.AppImage`.
    fn named(file: &str) -> Option<Self> {
        let letters: String = file
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_lowercase())
            .collect();
        Self::ALL.into_iter().find(|app| {
            letters.contains(match app {
                Self::BambuStudio => "bambustudio",
                Self::OrcaSlicer => "orcaslicer",
                Self::PrusaSlicer => "prusaslicer",
            })
        })
    }
}

/// Where slicers, and Bambu Connect ([`crate::connect`]), are looked for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Roots {
    /// Where programs install themselves on Windows, such as
    /// `C:\Program Files`.
    pub programs: Vec<PathBuf>,
    /// The search path.
    pub path: Vec<PathBuf>,
    /// Where Flatpak lists the apps it installed, on Linux.
    pub flatpaks: Vec<PathBuf>,
    /// The command Windows has for the links of Bambu Connect.
    pub link: Option<String>,
    /// Where a Linux desktop lists its apps, with the links each opens.
    pub apps: Vec<PathBuf>,
}

impl Roots {
    /// This computer's folders.
    pub fn system() -> Self {
        // A relative folder would depend on where the app was started.
        let folder = |name: &str| {
            env::var_os(name)
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
        };
        let path = env::var_os("PATH").unwrap_or_default();
        let path = env::split_paths(&path)
            .filter(|dir| dir.is_absolute())
            .collect();
        if cfg!(windows) {
            let mut programs: Vec<PathBuf> = ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"]
                .into_iter()
                .filter_map(folder)
                // An installation for one user.
                .chain(folder("LOCALAPPDATA").map(|dir| dir.join("Programs")))
                .collect();
            // The first two are the same folder for a 64-bit app.
            programs.dedup();
            Self {
                programs,
                path,
                link: crate::connect::registered(),
                ..Self::default()
            }
        } else {
            let data = folder("XDG_DATA_HOME")
                .or_else(|| folder("HOME").map(|home| home.join(".local/share")));
            // The folders every user's apps are in, as the desktops have them.
            let shared = env::var_os("XDG_DATA_DIRS").unwrap_or_default();
            let mut shared: Vec<PathBuf> = env::split_paths(&shared)
                .filter(|dir| dir.is_absolute())
                .collect();
            if shared.is_empty() {
                shared = vec!["/usr/local/share".into(), "/usr/share".into()];
            }
            let flatpaks: Vec<PathBuf> = data
                .iter()
                .map(|data| data.join("flatpak"))
                .chain([PathBuf::from("/var/lib/flatpak")])
                .map(|flatpak| flatpak.join("exports"))
                .collect();
            Self {
                path,
                apps: data
                    .into_iter()
                    .chain(shared)
                    .chain(flatpaks.iter().map(|flatpak| flatpak.join("share")))
                    .map(|data| data.join("applications"))
                    .collect(),
                flatpaks: flatpaks.iter().map(|flatpak| flatpak.join("bin")).collect(),
                ..Self::default()
            }
        }
    }

    /// The first program on the search path with this name.
    pub(crate) fn command(&self, name: &str) -> Option<PathBuf> {
        let file = format!("{name}{}", env::consts::EXE_SUFFIX);
        self.path
            .iter()
            .map(|dir| dir.join(&file))
            .find(|candidate| check(candidate).is_ok())
    }
}

/// How a slicer is started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Program {
    /// A program file.
    File(PathBuf),
    /// An app of Flatpak, which the `flatpak` program starts.
    Flatpak { flatpak: PathBuf, app: &'static str },
}

impl Program {
    /// The command that opens `file` in the slicer. The path is one
    /// argument, and no shell takes part.
    ///
    /// A Flatpak app sees only some of the user's folders. `@@` around the
    /// path has Flatpak hand it that one file where it cannot, as the
    /// app's own menu entry does.
    pub fn command(&self, file: &Path) -> Command {
        match self {
            Self::File(program) => {
                let mut command = Command::new(program);
                command.arg(file);
                // Windows also looks for a program's libraries in the
                // folder it was started in, and a project may come from
                // anywhere. A shortcut starts it in its own folder too.
                if cfg!(windows)
                    && let Some(folder) = program.parent()
                {
                    command.current_dir(folder);
                }
                command
            }
            Self::Flatpak { flatpak, app } => {
                let mut command = Command::new(flatpak);
                command.args([
                    OsStr::new("run"),
                    OsStr::new("--file-forwarding"),
                    OsStr::new(app),
                    OsStr::new("@@"),
                    file.as_os_str(),
                    OsStr::new("@@"),
                ]);
                command
            }
        }
    }
}

/// A slicer on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    /// Which slicer it is; `None` for a program the app does not know.
    pub app: Option<SlicerApp>,
    /// Its name, as the window and the assistant call it.
    pub name: String,
    pub program: Program,
}

impl Installed {
    fn known(app: SlicerApp, program: Program) -> Self {
        Self {
            app: Some(app),
            name: app.name().to_owned(),
            program,
        }
    }

    /// The program file at `path`, which the user pointed at. A file the
    /// app does not know keeps its own name, without the extension.
    pub fn picked(path: &Path) -> Result<Self, NotAProgram> {
        check(path)?;
        let named = |name: Option<&OsStr>| name.unwrap_or_default().to_string_lossy().into_owned();
        let program = Program::File(path.to_owned());
        Ok(match SlicerApp::named(&named(path.file_name())) {
            Some(app) => Self::known(app, program),
            None => Self {
                app: None,
                name: match imported_label(&named(path.file_stem())) {
                    name if name.is_empty() => "slicer".to_owned(),
                    name => name,
                },
                program,
            },
        })
    }
}

/// Why a file the user pointed at cannot be started as a slicer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NotAProgram {
    /// There is no file at its place.
    Missing,
    /// It is a file of another kind. On Windows only an `.exe` counts: a
    /// shell would run a `.bat` or a `.cmd`, and read the path of the
    /// part's file as part of its command.
    NotAProgram,
    /// It is not marked as a program, as an AppImage is not after its
    /// download (Linux).
    NotExecutable,
}

impl fmt::Display for NotAProgram {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Missing => "the program is not there any more",
            Self::NotAProgram if cfg!(windows) => "the file is not a program (.exe)",
            Self::NotAProgram => "it is not a program file",
            Self::NotExecutable => {
                "the file is not marked as a program: allow it to run in its properties"
            }
        })
    }
}

impl std::error::Error for NotAProgram {}

/// Whether the file at `path` can be started.
pub(crate) fn check(path: &Path) -> Result<(), NotAProgram> {
    if !path.is_absolute() {
        return Err(NotAProgram::NotAProgram);
    }
    let file = std::fs::metadata(path).map_err(|_| NotAProgram::Missing)?;
    if !file.is_file() {
        return Err(NotAProgram::NotAProgram);
    }
    executable(path, &file)
}

#[cfg(windows)]
fn executable(path: &Path, _: &std::fs::Metadata) -> Result<(), NotAProgram> {
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    {
        Ok(())
    } else {
        Err(NotAProgram::NotAProgram)
    }
}

#[cfg(not(windows))]
fn executable(_: &Path, file: &std::fs::Metadata) -> Result<(), NotAProgram> {
    use std::os::unix::fs::PermissionsExt;
    if file.permissions().mode() & 0o111 == 0 {
        Err(NotAProgram::NotExecutable)
    } else {
        Ok(())
    }
}

/// The slicers installed on this computer, at most one of each kind, in
/// the order of [`SlicerApp::ALL`]. It only asks the file system, never
/// starts a program, and may wait for a slow disk.
pub fn find(roots: &Roots) -> Vec<Installed> {
    SlicerApp::ALL
        .into_iter()
        .filter_map(|app| find_one(app, roots))
        .collect()
}

fn find_one(app: SlicerApp, roots: &Roots) -> Option<Installed> {
    let installed = roots
        .programs
        .iter()
        .flat_map(|root| {
            app.installs_to().iter().map(move |file| {
                file.split('/')
                    .fold(root.clone(), |dir, name| dir.join(name))
            })
        })
        .find(|candidate| candidate.is_file())
        .or_else(|| app.commands().iter().find_map(|name| roots.command(name)))
        .map(Program::File);
    let program = installed.or_else(|| {
        let id = app
            .flatpaks()
            .iter()
            .copied()
            .find(|id| roots.flatpaks.iter().any(|dir| dir.join(id).is_file()))?;
        let flatpak = roots.command("flatpak")?;
        Some(Program::Flatpak { flatpak, app: id })
    })?;
    Some(Installed::known(app, program))
}

/// The variables a program started from an AppImage must not inherit: the
/// AppImage points them into itself, so another program would load its
/// libraries and settings instead of the system's. Each comes with the
/// value it gets back, or `None` when nothing of it is left. `appdir` is
/// where the AppImage is mounted.
pub fn without_appimage(
    vars: impl IntoIterator<Item = (OsString, OsString)>,
    appdir: &Path,
) -> Vec<(OsString, Option<OsString>)> {
    const OWN: [&str; 4] = ["APPDIR", "APPIMAGE", "ARGV0", "OWD"];
    vars.into_iter()
        .filter_map(|(name, value)| {
            if OWN.iter().any(|own| name == *own) {
                return Some((name, None));
            }
            let entries: Vec<PathBuf> = env::split_paths(&value).collect();
            if !entries.iter().any(|entry| entry.starts_with(appdir)) {
                return None;
            }
            let rest = entries.iter().filter(|entry| !entry.starts_with(appdir));
            let rest = env::join_paths(rest).ok().filter(|rest| !rest.is_empty());
            Some((name, rest))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    /// A program file at `path`, with its folders.
    fn program(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    fn exe(name: &str) -> String {
        format!("{name}{}", env::consts::EXE_SUFFIX)
    }

    fn names(found: &[Installed]) -> Vec<&str> {
        found.iter().map(|i| i.name.as_str()).collect()
    }

    #[test]
    fn finds_each_slicer_where_its_windows_installer_puts_it() {
        let dir = TempDir::new().unwrap();
        let roots = Roots {
            programs: vec![dir.path().join("none"), dir.path().to_owned()],
            ..Roots::default()
        };
        assert_eq!(find(&roots), []);
        program(&dir.path().join("Prusa3D/PrusaSlicer/prusa-slicer.exe"));
        program(&dir.path().join("Bambu Studio/bambu-studio.exe"));
        assert_eq!(names(&find(&roots)), ["Bambu Studio", "PrusaSlicer"]);
        program(&dir.path().join("OrcaSlicer/orca-slicer.exe"));
        let found = find(&roots);
        assert_eq!(names(&found), ["Bambu Studio", "OrcaSlicer", "PrusaSlicer"]);
        assert_eq!(
            found[0].program,
            Program::File(dir.path().join("Bambu Studio/bambu-studio.exe"))
        );
    }

    #[test]
    fn finds_a_slicer_on_the_search_path() {
        let dir = TempDir::new().unwrap();
        let orca = dir.path().join(exe("orca-slicer"));
        let roots = Roots {
            path: vec![dir.path().join("none"), dir.path().to_owned()],
            ..Roots::default()
        };
        // A folder or a file of another kind is no program.
        fs::create_dir(&orca).unwrap();
        assert_eq!(find(&roots), []);
        fs::remove_dir(&orca).unwrap();
        #[cfg(unix)]
        {
            fs::write(&orca, "").unwrap();
            assert_eq!(find(&roots), []);
        }
        program(&orca);
        let found = find(&roots);
        assert_eq!(names(&found), ["OrcaSlicer"]);
        assert_eq!(found[0].program, Program::File(orca));
    }

    #[test]
    fn a_flatpak_is_started_by_flatpak_with_the_file_handed_over() {
        let dir = TempDir::new().unwrap();
        let (bin, apps) = (dir.path().join("bin"), dir.path().join("apps"));
        program(&apps.join("com.bambulab.BambuStudio"));
        let roots = Roots {
            path: vec![bin.clone()],
            flatpaks: vec![apps],
            ..Roots::default()
        };
        // Without Flatpak itself, nothing can start its app.
        assert_eq!(find(&roots), []);
        let flatpak = bin.join(exe("flatpak"));
        program(&flatpak);
        let found = find(&roots);
        assert_eq!(names(&found), ["Bambu Studio"]);
        let command = found[0].program.command(Path::new("/p/a b.3mf"));
        assert_eq!(command.get_program(), flatpak);
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            [
                "run",
                "--file-forwarding",
                "com.bambulab.BambuStudio",
                "@@",
                "/p/a b.3mf",
                "@@"
            ]
        );
        // An installed program goes before the Flatpak.
        let own = bin.join(exe("bambu-studio"));
        program(&own);
        assert_eq!(find(&roots)[0].program, Program::File(own));
    }

    #[test]
    fn a_picked_program_is_known_by_its_file_name() {
        let dir = TempDir::new().unwrap();
        let name_of = |file: &str| {
            let path = dir.path().join(file);
            program(&path);
            let picked = Installed::picked(&path).unwrap();
            assert_eq!(picked.program, Program::File(path));
            (picked.app, picked.name)
        };
        let known = |app: SlicerApp| (Some(app), app.name().to_owned());
        assert_eq!(
            name_of("Bambu_Studio_ubuntu-24.04_PR-9540.AppImage.exe"),
            known(SlicerApp::BambuStudio)
        );
        assert_eq!(
            name_of("OrcaSlicer_Linux_AppImage_V2.3.1.exe"),
            known(SlicerApp::OrcaSlicer)
        );
        assert_eq!(name_of("prusa-slicer.exe"), known(SlicerApp::PrusaSlicer));
        assert_eq!(name_of("SuperSlicer.exe"), (None, "SuperSlicer".into()));
        // The name goes into answers the assistant reads: one plain line.
        #[cfg(unix)]
        assert_eq!(name_of("a\nb.x"), (None, "a b".into()));
        assert_eq!(name_of("\u{202e}.exe"), (None, "slicer".into()));
    }

    #[test]
    fn a_file_that_is_no_program_is_refused() {
        let dir = TempDir::new().unwrap();
        let gone = dir.path().join("orca-slicer.exe");
        assert_eq!(Installed::picked(&gone), Err(NotAProgram::Missing));
        assert_eq!(Installed::picked(dir.path()), Err(NotAProgram::NotAProgram));
        assert_eq!(
            Installed::picked(Path::new("orca-slicer.exe")),
            Err(NotAProgram::NotAProgram)
        );
        let text = dir.path().join("notes.txt");
        fs::write(&text, "").unwrap();
        let why = Installed::picked(&text).unwrap_err();
        if cfg!(windows) {
            assert_eq!(why, NotAProgram::NotAProgram);
            // A shell would run it.
            let script = dir.path().join("orca-slicer.cmd");
            fs::write(&script, "").unwrap();
            assert_eq!(Installed::picked(&script), Err(NotAProgram::NotAProgram));
        } else {
            assert_eq!(why, NotAProgram::NotExecutable);
        }
    }

    #[test]
    fn a_program_started_from_an_appimage_gets_the_systems_own_folders_back() {
        let appdir = Path::new("/tmp/.mount_acw");
        let vars = [
            ("APPIMAGE", "/home/u/acw.AppImage"),
            ("APPDIR", "/tmp/.mount_acw"),
            ("LD_LIBRARY_PATH", "/tmp/.mount_acw/usr/lib"),
            ("XDG_DATA_DIRS", "/tmp/.mount_acw/usr/share:/usr/share"),
            ("HOME", "/home/u"),
            ("LANG", "de_DE.UTF-8"),
        ]
        .map(|(name, value)| (OsString::from(name), OsString::from(value)));
        if cfg!(windows) {
            return; // AppImages are Linux's, and so is the `:` between the folders.
        }
        assert_eq!(
            without_appimage(vars, appdir),
            [
                ("APPIMAGE".into(), None),
                ("APPDIR".into(), None),
                ("LD_LIBRARY_PATH".into(), None),
                ("XDG_DATA_DIRS".into(), Some("/usr/share".into())),
            ]
        );
    }

    #[test]
    fn this_computers_folders_are_absolute() {
        let roots = Roots::system();
        for dir in roots
            .programs
            .iter()
            .chain(&roots.path)
            .chain(&roots.flatpaks)
        {
            assert!(dir.is_absolute(), "{}", dir.display());
        }
    }
}
