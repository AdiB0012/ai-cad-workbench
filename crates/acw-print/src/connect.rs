//! Bambu Connect on this computer, and how it gets a sliced plate (F-807).
//!
//! Bambu Connect is Bambu Lab's own program that sends prints to its
//! printers. Any program but Bambu Studio has to go through it. The app
//! never links, ships or installs it (NF-25). A job is handed over with a
//! link that the system opens in it, as Bambu Lab documents it
//! (<https://wiki.bambulab.com/en/software/third-party-integration>):
//!
//! ```text
//! bambu-connect://import-file?path=%2Ftmp%2Fcube.gcode.3mf&name=Cube&version=1.0.0
//! ```
//!
//! By that, Bambu Connect only opens the file. The user picks the printer
//! there and sends it, so the last click is never the app's (F-810).
//!
//! [`find`] looks for the program that opens such links, since a link that
//! nothing opens would do nothing, or show a window of the system's that
//! says less than the app can.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::open::{Roots, check};

/// The program's name, as it writes it.
pub const NAME: &str = "Bambu Connect";

/// Where Bambu Lab describes it and offers its download.
pub const PAGE: &str = "https://wiki.bambulab.com/en/software/bambu-connect";

/// What its links start with, before the `:`.
pub(crate) const SCHEME: &str = "bambu-connect";

/// The version of the link's format.
const VERSION: &str = "1.0.0";

/// What the system puts the link in place of, in the command of a program
/// that opens links.
const LINK: &str = "%1";

/// The program that opens the links of Bambu Connect here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Connect {
    /// The program Windows has for them, with its arguments.
    Program { program: PathBuf, args: Vec<String> },
    /// The app a Linux desktop has for them, which this program starts.
    Desktop { open: PathBuf },
}

/// Looks for Bambu Connect. `None` when it is not installed, also when the
/// system still knows a program that is gone.
pub fn find(roots: &Roots) -> Option<Connect> {
    if let Some((program, args)) = roots.link.as_deref().and_then(split) {
        return check(&program)
            .is_ok()
            .then_some(Connect::Program { program, args });
    }
    if roots.apps.iter().any(|folder| opens_links(folder)) {
        let open = roots.command("xdg-open")?;
        return Some(Connect::Desktop { open });
    }
    None
}

impl Connect {
    /// The command that opens the sliced plate `file`, an absolute path, in
    /// Bambu Connect under the name `name`. `None` for a path that is no
    /// text, which no link can hold.
    ///
    /// No shell reads the link, and it has only letters, digits and a few
    /// marks that mean nothing on a command line.
    pub fn command(&self, file: &Path, name: &str) -> Option<Command> {
        let link = link(file, name)?;
        Some(match self {
            Self::Program { program, args } => {
                let mut command = Command::new(program);
                command.args(args.iter().map(|arg| arg.replace(LINK, &link)));
                if !args.iter().any(|arg| arg.contains(LINK)) {
                    command.arg(link);
                }
                // As for a slicer: Windows looks for libraries in the folder
                // a program was started in.
                if let Some(folder) = program.parent().filter(|_| cfg!(windows)) {
                    command.current_dir(folder);
                }
                command
            }
            Self::Desktop { open } => {
                let mut command = Command::new(open);
                command.arg(link);
                command
            }
        })
    }
}

/// The link that has Bambu Connect open `file` under the name `name`.
fn link(file: &Path, name: &str) -> Option<String> {
    let path = file.is_absolute().then(|| file.to_str())??;
    Some(format!(
        "{SCHEME}://import-file?path={}&name={}&version={VERSION}",
        encoded(path),
        encoded(name)
    ))
}

/// `text` as JavaScript's `encodeURIComponent` writes it, which Bambu Lab's
/// page asks for.
fn encoded(text: &str) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            out.push(char::from(byte));
        } else {
            // Writing to a text never fails.
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// The program and the arguments in a command as Windows keeps it for a kind
/// of link, such as `"C:\...\Bambu Connect.exe" "%1"`.
fn split(command: &str) -> Option<(PathBuf, Vec<String>)> {
    let mut words: Vec<String> = Vec::new();
    let mut rest = command.trim();
    while !rest.is_empty() {
        let (word, after) = match rest.strip_prefix('"') {
            Some(quoted) => quoted.split_once('"')?,
            None => rest.split_once(' ').unwrap_or((rest, "")),
        };
        words.push(word.to_string());
        rest = after.trim_start();
    }
    let program = PathBuf::from(words.first()?);
    Some((program, words.split_off(1)))
}

/// Whether an app in the `folder` of a Linux desktop opens the links.
fn opens_links(folder: &Path) -> bool {
    let wanted = format!("x-scheme-handler/{SCHEME}");
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "desktop"))
        .filter_map(|path| std::fs::read_to_string(path).ok())
        .any(|text| {
            text.lines()
                .filter_map(|line| line.strip_prefix("MimeType="))
                .any(|kinds| kinds.split(';').any(|kind| kind.trim() == wanted))
        })
}

/// The command Windows has for the links, from its registry. The user's own
/// programs and those of the whole computer are both under this key.
#[cfg(windows)]
pub(crate) fn registered() -> Option<String> {
    let key = winreg::RegKey::predef(winreg::enums::HKEY_CLASSES_ROOT)
        .open_subkey(SCHEME)
        .ok()?;
    // Windows opens a link with a program only when this value is there.
    key.get_value::<String, _>("URL Protocol").ok()?;
    key.open_subkey(r"shell\open\command")
        .ok()?
        .get_value("")
        .ok()
}

#[cfg(not(windows))]
pub(crate) fn registered() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    /// A file at `path` that can be started.
    fn program(path: &Path) {
        std::fs::write(path, "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    fn line(command: &Command) -> Vec<String> {
        std::iter::once(command.get_program())
            .chain(command.get_args())
            .map(|word| word.to_str().unwrap().to_string())
            .collect()
    }

    /// An absolute path on this system.
    const FILE: &str = if cfg!(windows) {
        r"C:\tmp\cube.gcode.3mf"
    } else {
        "/tmp/cube.gcode.3mf"
    };
    const FILE_IN_LINK: &str = if cfg!(windows) {
        "C%3A%5Ctmp%5Ccube.gcode.3mf"
    } else {
        "%2Ftmp%2Fcube.gcode.3mf"
    };

    #[test]
    fn the_link_is_the_one_bambu_lab_documents() {
        // The example on its page, whose path is one of Linux and macOS.
        #[cfg(unix)]
        assert_eq!(
            link(Path::new("/tmp/cube.gcode.3mf"), "Cube").unwrap(),
            "bambu-connect://import-file?path=%2Ftmp%2Fcube.gcode.3mf&name=Cube&version=1.0.0"
        );
        // A name cannot add to the link, nor to a command line.
        assert_eq!(
            link(Path::new(FILE), "Träger \"links\" &path=x 50%").unwrap(),
            format!(
                "bambu-connect://import-file?path={FILE_IN_LINK}\
                 &name=Tr%C3%A4ger%20%22links%22%20%26path%3Dx%2050%25&version=1.0.0"
            )
        );
        assert_eq!(encoded("aZ09-_.!~*'()"), "aZ09-_.!~*'()");
        assert_eq!(link(Path::new("cube.gcode.3mf"), "Cube"), None);
    }

    #[test]
    fn windows_command_is_split_into_the_program_and_its_arguments() {
        let split = |command: &str| {
            let (program, args) = split(command)?;
            Some((program.to_str().unwrap().to_string(), args))
        };
        let exe = r"C:\Users\Ada\AppData\Local\Programs\bambu-connect\Bambu Connect.exe";
        assert_eq!(
            split(&format!("\"{exe}\" \"%1\"")),
            Some((exe.into(), vec!["%1".into()]))
        );
        assert_eq!(
            split(&format!("\"{exe}\" --open=%1 -v")),
            Some((exe.into(), vec!["--open=%1".into(), "-v".into()]))
        );
        assert_eq!(
            split(r"C:\bc.exe %1"),
            Some((r"C:\bc.exe".into(), vec!["%1".into()]))
        );
        assert_eq!(split("  "), None);
        assert_eq!(split("\"never closed"), None);
    }

    #[test]
    fn the_program_the_system_has_for_the_links_is_started_with_one() {
        let dir = TempDir::new().unwrap();
        let exe = dir.path().join("Bambu Connect.exe");
        let exe = exe.to_str().unwrap();
        let roots = |command: String| Roots {
            link: Some(command),
            ..Roots::default()
        };
        let known = roots(format!("\"{exe}\" \"%1\""));
        assert_eq!(find(&known), None, "it was taken off the computer");
        program(Path::new(exe));
        let link = link(Path::new(FILE), "Cube").unwrap();
        let started = |roots: &Roots| {
            let connect = find(roots).unwrap();
            line(&connect.command(Path::new(FILE), "Cube").unwrap())
        };
        assert_eq!(started(&known), [exe, &link]);
        assert_eq!(
            started(&roots(format!("\"{exe}\" --open=%1 -v"))),
            [exe, &format!("--open={link}"), "-v"]
        );
        assert_eq!(started(&roots(format!("\"{exe}\""))), [exe, &link]);
        assert_eq!(find(&Roots::default()), None);
    }

    #[test]
    #[cfg(unix)]
    fn a_linux_desktop_opens_the_link_in_the_app_it_has_for_it() {
        let dir = TempDir::new().unwrap();
        let open = dir.path().join("xdg-open");
        program(&open);
        let roots = Roots {
            path: vec![dir.path().to_owned()],
            apps: vec![dir.path().join("none"), dir.path().to_owned()],
            ..Roots::default()
        };
        let entry = |kinds: &str| {
            let text = format!("[Desktop Entry]\nName=x\nMimeType={kinds}\n");
            std::fs::write(dir.path().join("x.desktop"), text).unwrap();
        };
        assert_eq!(find(&roots), None);
        entry("text/plain;x-scheme-handler/bambu-connect-old;");
        assert_eq!(find(&roots), None);
        entry("text/plain;x-scheme-handler/bambu-connect;");
        let connect = find(&roots).unwrap();
        assert_eq!(connect, Connect::Desktop { open: open.clone() });
        let command = connect.command(Path::new(FILE), "Cube").unwrap();
        assert_eq!(
            line(&command),
            [
                open.to_str().unwrap(),
                &link(Path::new(FILE), "Cube").unwrap()
            ]
        );
    }
}
