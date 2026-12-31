//! The programs outside the app that open the user's files: the slicer
//! (F-509, spec section 4.8) and the system's file manager.
//!
//! [`acw_print::open`] knows the slicers and how each is started. This
//! module keeps which one the user picked, starts it, and shows a file in
//! its folder. Each program is one of its own: it is never part of the app
//! (NF-25), it outlives the app, and it gets the file's path as one
//! argument, which no shell reads.
//!
//! That a program started is all the app learns. Whether the slicer then
//! shows the part, only the user sees. So the window says that the slicer
//! was opened, and never that the part was sliced or printed (F-810).

use std::io;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use acw_checks::support_angle_deg;
use acw_print::connect::{self, Connect};
use acw_print::open::{self, Installed, NotAProgram, Roots, SlicerApp};
use acw_store::layout;
use acw_tools::SlicerOpener;
use serde::{Deserialize, Serialize};

use crate::workbench::Failure;

/// The slicer the user picked in Settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlicerChoice {
    /// The installed one of this kind, wherever it is.
    App(SlicerApp),
    /// The program at this path, which the user pointed at.
    Program(String),
}

/// Starts a command: [`start`], or a test's stand-in.
pub type Starter = Arc<dyn Fn(Command) -> io::Result<()> + Send + Sync>;

/// What a look for slicers found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Looked {
    found: Vec<Installed>,
    /// The program the user pointed at, or why it cannot be started.
    picked: Option<Result<Installed, NotAProgram>>,
    /// Bambu Connect, which takes a sliced plate to the printer (F-807).
    connect: Option<Connect>,
}

struct Inner {
    /// Where slicers are looked for; `None` for this computer's folders.
    roots: Option<Roots>,
    start: Starter,
    choice: Option<SlicerChoice>,
    /// `None` until the first look.
    looked: Option<Looked>,
}

/// The slicer and the file manager, shared by the workbench, the open
/// project's command path and the window's commands.
#[derive(Clone)]
pub struct Programs(Arc<Mutex<Inner>>);

impl Default for Programs {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Inner {
            roots: None,
            start: Arc::new(start),
            choice: None,
            looked: None,
        })))
    }
}

impl std::fmt::Debug for Programs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Programs").finish_non_exhaustive()
    }
}

impl Programs {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Looks for slicers in `roots`, and starts programs with `start`, from
    /// now on: a test's own.
    pub fn stand_in(&self, roots: Roots, start: Starter) {
        let mut inner = self.inner();
        inner.roots = Some(roots);
        inner.start = start;
        inner.looked = None;
    }

    /// The slicer to use from now on. What the last look found stays, and a
    /// picked program is looked at with the next one.
    pub fn choose(&self, choice: Option<SlicerChoice>) {
        self.inner().choice = choice;
    }

    /// Looks for the slicers installed now, and at the program the user
    /// pointed at. It only asks the file system, which may be slow: it
    /// holds no lock meanwhile, and runs off the main thread (NF-05).
    pub fn look(&self) -> Looked {
        self.look_with(open::find)
    }

    /// [`Programs::look`], with `find` to look for the installed ones. It
    /// looks again when the user picked another slicer meanwhile: what it
    /// found is then no answer to that pick.
    fn look_with(&self, find: impl Fn(&Roots) -> Vec<Installed>) -> Looked {
        loop {
            let (roots, choice) = {
                let inner = self.inner();
                (inner.roots.clone(), inner.choice.clone())
            };
            let roots = roots.unwrap_or_else(Roots::system);
            let looked = Looked {
                found: find(&roots),
                connect: connect::find(&roots),
                picked: match &choice {
                    Some(SlicerChoice::Program(path)) => Some(Installed::picked(Path::new(path))),
                    Some(SlicerChoice::App(_)) | None => None,
                },
            };
            let mut inner = self.inner();
            if inner.choice == choice {
                inner.looked = Some(looked.clone());
                return looked;
            }
        }
    }

    /// Whether one of `app`'s kind was found at the last look.
    pub fn has(&self, app: SlicerApp) -> bool {
        let inner = self.inner();
        inner
            .looked
            .iter()
            .flat_map(|looked| &looked.found)
            .any(|slicer| slicer.app == Some(app))
    }

    /// The slicers the last look found, the one in use first: what a part's
    /// print time is worked out with (F-510). None before the first look.
    pub fn slicers(&self) -> Vec<Installed> {
        let inner = self.inner();
        let Some(looked) = &inner.looked else {
            return Vec::new();
        };
        let in_use = in_use(looked, inner.choice.as_ref());
        let others = looked.found.iter().filter(|other| Some(*other) != in_use);
        in_use.into_iter().chain(others).cloned().collect()
    }

    /// Starts the slicer in use with `file`, and answers its name. It looks
    /// for the slicers again first: one may have come or gone since.
    ///
    /// An error is in English, since the assistant reads it too, and names
    /// no path, which may hold the user's name (NF-13).
    fn open(&self, file: &Path) -> Result<String, String> {
        let looked = self.look();
        let (choice, start) = {
            let inner = self.inner();
            (inner.choice.clone(), Arc::clone(&inner.start))
        };
        let slicer = in_use(&looked, choice.as_ref()).ok_or(
            "no slicer was found on this computer; the user installs one, or picks its program \
             in Settings > Printers and calibration",
        )?;
        start(slicer.program.command(file))
            .map_err(|err| format!("{} did not start: {}", slicer.name, err.kind()))?;
        Ok(slicer.name.clone())
    }

    /// Hands `file`, an absolute path to a sliced plate, to Bambu Connect,
    /// which shows it as `name`, and answers the program's name. An error is
    /// as one of [`Programs::open`].
    pub fn send(&self, file: &Path, name: &str) -> Result<String, String> {
        let looked = self.look();
        let connect = looked.connect.ok_or_else(|| {
            format!(
                "{} was not found on this computer; the user installs it from {}",
                connect::NAME,
                connect::PAGE
            )
        })?;
        let command = connect
            .command(file, name)
            .ok_or("the path of the file is not Unicode text")?;
        let start = Arc::clone(&self.inner().start);
        start(command).map_err(|err| format!("{} did not start: {}", connect::NAME, err.kind()))?;
        Ok(connect::NAME.to_owned())
    }

    /// Opens the page to get Bambu Connect from, in the user's browser.
    pub fn show_connect_page(&self) -> Result<(), Failure> {
        let start = Arc::clone(&self.inner().start);
        start(browse_command(connect::PAGE)).map_err(|err| {
            Failure::new(
                "page_not_shown",
                format!("the browser did not start: {}", err.kind()),
            )
        })
    }

    /// Shows `file`, a path from the project folder `root` as an export's
    /// answer names it, in the system's file manager. Only a file of the
    /// project's `exports/` is shown.
    pub fn show(&self, root: &Path, file: &str) -> Result<(), Failure> {
        self.show_saved(&exported(root, file)?)
    }

    /// Shows `file`, which the user just saved where they wanted it, in the
    /// system's file manager. The path is the core's own, never one from
    /// the window.
    pub fn show_saved(&self, file: &Path) -> Result<(), Failure> {
        let start = Arc::clone(&self.inner().start);
        start(show_command(file)).map_err(|err| {
            Failure::new(
                "folder_not_shown",
                format!("the file manager did not start: {}", err.kind()),
            )
        })
    }

    /// What the window shows of it.
    pub fn view(&self) -> SlicerView {
        let inner = self.inner();
        let choice = inner.choice.as_ref();
        let Some(looked) = &inner.looked else {
            return SlicerView::default();
        };
        SlicerView {
            looked: true,
            found: looked
                .found
                .iter()
                .filter_map(|slicer| {
                    Some(FoundView {
                        app: slicer.app?,
                        name: slicer.name.clone(),
                    })
                })
                .collect(),
            chosen: choice.map(|choice| match choice {
                SlicerChoice::App(app) => ChosenView {
                    app: Some(*app),
                    name: app.name().to_owned(),
                    program: None,
                    problem: (!looked.found.iter().any(|s| s.app == Some(*app)))
                        .then_some(NotAProgram::Missing),
                },
                SlicerChoice::Program(path) => ChosenView {
                    app: None,
                    name: match &looked.picked {
                        Some(Ok(slicer)) => slicer.name.clone(),
                        // The path beside it says which one.
                        _ => String::new(),
                    },
                    program: Some(path.clone()),
                    problem: looked
                        .picked
                        .as_ref()
                        .and_then(|p| p.as_ref().err())
                        .copied(),
                },
            }),
            in_use: in_use(looked, choice).map(|slicer| slicer.name.clone()),
            connect: looked.connect.is_some(),
            support_angle_deg: support_angle_deg(),
        }
    }
}

/// The slicer that opens the user's parts: the one the user picked, while
/// it is there, or else the first one found.
fn in_use<'a>(looked: &'a Looked, choice: Option<&SlicerChoice>) -> Option<&'a Installed> {
    let chosen = match choice {
        Some(SlicerChoice::App(app)) => looked.found.iter().find(|s| s.app == Some(*app)),
        Some(SlicerChoice::Program(_)) => looked.picked.as_ref().and_then(|p| p.as_ref().ok()),
        None => None,
    };
    chosen.or_else(|| looked.found.first())
}

/// The program the user pointed at, as the settings keep it.
pub fn picked(path: &Path) -> Result<SlicerChoice, Failure> {
    let refused = |why: String| Failure::new("not_a_slicer", why);
    Installed::picked(path).map_err(|why| refused(why.to_string()))?;
    // The settings file and the window hold text.
    let text = path
        .to_str()
        .ok_or_else(|| refused("its path is not Unicode text".to_owned()))?;
    Ok(SlicerChoice::Program(text.to_owned()))
}

/// The slicer slice: what opens the user's parts, and what else could.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SlicerView {
    /// Whether the app has looked for slicers yet.
    pub looked: bool,
    /// The slicers found on this computer.
    pub found: Vec<FoundView>,
    /// What the user picked; `None` until then.
    pub chosen: Option<ChosenView>,
    /// The name of the slicer that opens the parts, or `None` when there is
    /// none.
    pub in_use: Option<String>,
    /// Whether Bambu Connect is there, which takes a sliced plate to the
    /// printer.
    pub connect: bool,
    /// The threshold angle to set there for a part that prints with supports,
    /// in degrees from the level.
    pub support_angle_deg: Option<u32>,
}

/// A slicer the app found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FoundView {
    pub app: SlicerApp,
    pub name: String,
}

/// The slicer the user picked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChosenView {
    /// `None` for a program the user pointed at.
    pub app: Option<SlicerApp>,
    /// Its name; empty for a program that cannot be used.
    pub name: String,
    /// The path of the program the user pointed at.
    pub program: Option<String>,
    /// Why it cannot be used now. The first slicer found stands in for it.
    pub problem: Option<NotAProgram>,
}

/// Opens the files of the project in `root` in the slicer in use.
#[derive(Debug, Clone)]
pub struct ProjectSlicer {
    root: PathBuf,
    programs: Programs,
}

impl ProjectSlicer {
    pub fn new(root: &Path, programs: Programs) -> Self {
        Self {
            root: root.to_owned(),
            programs,
        }
    }
}

impl SlicerOpener for ProjectSlicer {
    fn open(&self, file: &str) -> Result<String, String> {
        let file = exported(&self.root, file).map_err(|failure| failure.detail)?;
        self.programs.open(&file)
    }
}

/// The absolute path of `file`, a file straight in the `exports/` of the
/// project in `root`, named from the project folder.
fn exported(root: &Path, file: &str) -> Result<PathBuf, Failure> {
    let refused = |why: &str| Failure::new("not_an_exported_file", why);
    let name = file
        .strip_prefix(layout::EXPORTS)
        .and_then(|rest| rest.strip_prefix('/'))
        .map(Path::new)
        .filter(|name| {
            let mut parts = name.components();
            matches!(parts.next(), Some(Component::Normal(only)) if only == name.as_os_str())
        })
        .ok_or_else(|| refused("it is not a file of the project's exports/"))?;
    let folder = crate::geometry::exports_dir(root).map_err(|err| refused(&err.message))?;
    let path = std::path::absolute(folder.join(name))
        .map_err(|err| Failure::new("io", err.kind().to_string()))?;
    // The link itself, not what it points to.
    if std::fs::symlink_metadata(&path).is_ok_and(|there| there.is_file()) {
        Ok(path)
    } else {
        Err(refused("the file is not in exports/ any more"))
    }
}

/// Explorer, as Windows has it.
#[cfg(windows)]
fn explorer() -> Command {
    let program = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|root| root.is_absolute())
        .map_or_else(
            || PathBuf::from("explorer.exe"),
            |root| root.join("explorer.exe"),
        );
    Command::new(program)
}

/// The command that opens the web `page`, one of the app's own, in the
/// user's browser.
fn browse_command(page: &str) -> Command {
    #[cfg(windows)]
    let mut command = explorer();
    #[cfg(not(windows))]
    let mut command = Command::new("xdg-open");
    command.arg(page);
    command
}

/// The command that shows `file` in Explorer, selected in its folder.
/// Explorer reads its command line itself: a comma ends an argument, and
/// the quotes keep a path with one whole. No Windows path holds a quote.
#[cfg(windows)]
fn show_command(file: &Path) -> Command {
    use std::os::windows::process::CommandExt;
    let mut selected = std::ffi::OsString::from("/select,\"");
    selected.push(file);
    selected.push("\"");
    let mut command = explorer();
    command.raw_arg(selected);
    command
}

/// The command that opens the folder of `file` in the desktop's file
/// manager. Linux has no one way to select a file in it.
#[cfg(not(windows))]
fn show_command(file: &Path) -> Command {
    let mut command = Command::new("xdg-open");
    command.arg(file.parent().unwrap_or(file));
    command
}

/// Takes the folders an AppImage of the app added for itself out of what
/// `command` gets of the environment.
pub fn without_the_apps_own(command: &mut Command) {
    let Some(appdir) = std::env::var_os("APPDIR").filter(|dir| !dir.is_empty()) else {
        return;
    };
    for (name, value) in open::without_appimage(std::env::vars_os(), Path::new(&appdir)) {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
}

/// Starts `command` as a program of its own, which outlives the app and
/// gets nothing of it: no input, no output, and none of the folders an
/// AppImage of the app added for itself.
pub fn start(mut command: Command) -> io::Result<()> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    without_the_apps_own(&mut command);
    // A signal to the app's group, such as Ctrl+C in a terminal, does not
    // end the slicer with the user's work in it.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command.spawn()?;
    // Someone has to take in its end, or it stays in the process table.
    let _ = std::thread::Builder::new()
        .name("outside-program".into())
        .spawn(move || child.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    /// Programs with the slicers `installed` in a stand-in for Program
    /// Files, that note each command instead of starting it.
    fn programs(dir: &Path, installed: &[&str]) -> (Programs, Arc<Mutex<Vec<Vec<String>>>>) {
        for file in installed {
            let file = dir.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, "").unwrap();
        }
        let started = Arc::new(Mutex::new(Vec::new()));
        let noted = Arc::clone(&started);
        let programs = Programs::default();
        programs.stand_in(
            Roots {
                programs: vec![dir.to_owned()],
                ..Roots::default()
            },
            Arc::new(move |command| {
                let mut line = vec![command.get_program().to_str().unwrap().to_owned()];
                line.extend(command.get_args().map(|a| a.to_str().unwrap().to_owned()));
                noted.lock().unwrap().push(line);
                Ok(())
            }),
        );
        (programs, started)
    }

    const BAMBU: &str = "Bambu Studio/bambu-studio.exe";
    const ORCA: &str = "OrcaSlicer/orca-slicer.exe";

    #[test]
    fn the_first_slicer_found_opens_the_file_until_the_user_picks_one() {
        let dir = TempDir::new().unwrap();
        let (programs, started) = programs(dir.path(), &[BAMBU, ORCA]);
        assert_eq!(programs.view(), SlicerView::default());
        let file = Path::new("/p/a b.3mf");
        assert_eq!(programs.open(file).unwrap(), "Bambu Studio");
        programs.choose(Some(SlicerChoice::App(SlicerApp::OrcaSlicer)));
        assert_eq!(programs.open(file).unwrap(), "OrcaSlicer");
        let started = started.lock().unwrap();
        assert!(started[0][0].ends_with("bambu-studio.exe"), "{started:?}");
        assert!(started[1][0].ends_with("orca-slicer.exe"), "{started:?}");
        assert_eq!(started[1][1..], ["/p/a b.3mf"]);
        let view = programs.view();
        assert_eq!(view.in_use.as_deref(), Some("OrcaSlicer"));
        assert_eq!(view.chosen.unwrap().problem, None);
        // What the window tells the user to set there.
        assert_eq!(view.support_angle_deg, Some(44));
    }

    #[test]
    fn a_picked_slicer_that_is_gone_says_so_and_another_stands_in() {
        let dir = TempDir::new().unwrap();
        let (programs, _) = programs(dir.path(), &[ORCA]);
        programs.choose(Some(SlicerChoice::App(SlicerApp::PrusaSlicer)));
        assert_eq!(programs.open(Path::new("/p/a.3mf")).unwrap(), "OrcaSlicer");
        let chosen = programs.view().chosen.unwrap();
        assert_eq!(chosen.name, "PrusaSlicer");
        assert_eq!(chosen.problem, Some(NotAProgram::Missing));

        let gone = dir.path().join("Mein Slicer.exe");
        programs.choose(Some(SlicerChoice::Program(gone.to_str().unwrap().into())));
        programs.look();
        let view = programs.view();
        let chosen = view.chosen.unwrap();
        assert_eq!(chosen.program.as_deref(), gone.to_str());
        assert_eq!(chosen.problem, Some(NotAProgram::Missing));
        assert_eq!(view.in_use.as_deref(), Some("OrcaSlicer"));
    }

    #[test]
    fn without_a_slicer_the_answer_says_where_to_pick_one_and_names_no_path() {
        let dir = TempDir::new().unwrap();
        let (programs, started) = programs(dir.path(), &[]);
        let why = programs.open(Path::new("/home/ada/p.3mf")).unwrap_err();
        assert!(why.contains("Settings > Printers and calibration"), "{why}");
        assert!(started.lock().unwrap().is_empty());
        assert_eq!(programs.view().in_use, None);

        // One that is there and does not start: the kind of the failure,
        // without the path in the system's own words.
        std::fs::create_dir_all(dir.path().join("OrcaSlicer")).unwrap();
        std::fs::write(dir.path().join(ORCA), "").unwrap();
        programs.stand_in(
            Roots {
                programs: vec![dir.path().to_owned()],
                ..Roots::default()
            },
            Arc::new(|_| Err(io::Error::from(io::ErrorKind::PermissionDenied))),
        );
        let why = programs.open(Path::new("/home/ada/p.3mf")).unwrap_err();
        assert_eq!(why, "OrcaSlicer did not start: permission denied");
    }

    #[test]
    fn only_a_file_of_the_exports_folder_is_shown() {
        let dir = TempDir::new().unwrap();
        let root = dir.path().join("Rad, groß");
        let (programs, started) = programs(dir.path(), &[]);
        std::fs::create_dir_all(root.join("exports/deeper")).unwrap();
        for file in [
            "exports/hub-1a2b3c4d.stl",
            "exports/deeper/x.stl",
            "project.toml",
        ] {
            std::fs::write(root.join(file), "").unwrap();
        }
        for file in [
            "exports/../project.toml",
            "project.toml",
            "exports/deeper/x.stl",
            "exports/deeper",
            "exports/",
            "exports/.",
            "exports",
            "exports/gone.stl",
            "",
        ] {
            let refused = programs.show(&root, file).unwrap_err();
            assert_eq!(refused.code, "not_an_exported_file", "{file}");
        }
        assert!(started.lock().unwrap().is_empty());
        programs.show(&root, "exports/hub-1a2b3c4d.stl").unwrap();
        let started = started.lock().unwrap();
        if cfg!(windows) {
            assert!(started[0][0].ends_with("explorer.exe"), "{started:?}");
        } else {
            let folder = root.join("exports");
            assert_eq!(started[0], ["xdg-open", folder.to_str().unwrap()]);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_exports_is_neither_shown_nor_opened() {
        let dir = TempDir::new().unwrap();
        let root = dir.path().join("p");
        let (programs, started) = programs(dir.path(), &[ORCA]);
        std::fs::create_dir_all(root.join("exports")).unwrap();
        std::fs::write(dir.path().join("elsewhere.3mf"), "").unwrap();
        std::os::unix::fs::symlink(
            dir.path().join("elsewhere.3mf"),
            root.join("exports/hub.3mf"),
        )
        .unwrap();
        programs.show(&root, "exports/hub.3mf").unwrap_err();
        ProjectSlicer::new(&root, programs)
            .open("exports/hub.3mf")
            .unwrap_err();
        assert!(started.lock().unwrap().is_empty());
    }

    #[test]
    fn a_pick_during_a_look_is_looked_at_too() {
        let dir = TempDir::new().unwrap();
        let (programs, _) = programs(dir.path(), &[BAMBU]);
        let own = std::env::current_exe().unwrap();
        let picks = Mutex::new(vec![SlicerChoice::Program(own.to_str().unwrap().into())]);
        // The user picks a program while the first look still runs.
        programs.look_with(|roots| {
            if let Some(pick) = picks.lock().unwrap().pop() {
                programs.choose(Some(pick));
            }
            open::find(roots)
        });
        let view = programs.view();
        let chosen = view.chosen.unwrap();
        assert_eq!(chosen.problem, None);
        assert!(!chosen.name.is_empty());
        assert_eq!(view.in_use, Some(chosen.name));
    }

    #[test]
    fn a_picked_program_is_kept_by_its_path() {
        let dir = TempDir::new().unwrap();
        let refused = picked(&dir.path().join("gone.exe")).unwrap_err();
        assert_eq!(refused.code, "not_a_slicer");
        let own = std::env::current_exe().unwrap();
        assert_eq!(
            picked(&own).unwrap(),
            SlicerChoice::Program(own.to_str().unwrap().into())
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_is_there_starts_and_one_that_is_not_says_so() {
        let dir = TempDir::new().unwrap();
        let mark = dir.path().join("started");
        let mut touch = Command::new("touch");
        touch.arg(&mark);
        start(touch).unwrap();
        let asked = std::time::Instant::now();
        while !mark.exists() {
            assert!(asked.elapsed().as_secs() < 5, "it never ran");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let err = start(Command::new(dir.path().join("none"))).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }
}
