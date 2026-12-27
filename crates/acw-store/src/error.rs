//! The one error type of `acw-store` (.claude/rules/rust.md).

use std::fmt;
use std::path::PathBuf;

/// Everything that can go wrong reading or writing a project or the
/// library database.
#[derive(Debug)]
pub enum Error {
    /// The operating system refused a file operation.
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    /// A TOML file does not parse, or does not have the expected fields.
    Toml { path: PathBuf, message: String },
    /// A JSON file does not parse.
    Json { path: PathBuf, message: String },
    /// The folder holds no `project.toml`.
    NotAProject { path: PathBuf },
    /// A new project would overwrite files that are already there.
    NotEmpty { path: PathBuf },
    /// A file was written by a newer version of the app, or by none this
    /// version can migrate from.
    UnsupportedVersion {
        path: PathBuf,
        found: u32,
        supported: u32,
    },
    /// A value in a project file is not allowed.
    Invalid { path: PathBuf, message: String },
    /// Another app instance has the project open.
    Locked { path: PathBuf },
    /// The library database refused a call, or the file is not one.
    Database { path: PathBuf, message: String },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Toml { path, message } | Self::Json { path, message } => {
                write!(f, "{}: {message}", path.display())
            }
            Self::NotAProject { path } => {
                write!(
                    f,
                    "{} is not a project: it has no project.toml",
                    path.display()
                )
            }
            Self::NotEmpty { path } => write!(
                f,
                "{} is not empty, so a new project would mix with what is there",
                path.display()
            ),
            Self::UnsupportedVersion {
                path,
                found,
                supported,
            } => {
                if found > supported {
                    write!(
                        f,
                        "{} has schema version {found}, written by a newer app; this app reads up to {supported}",
                        path.display()
                    )
                } else {
                    write!(
                        f,
                        "{} has schema version {found}, and this app cannot migrate it to {supported}",
                        path.display()
                    )
                }
            }
            Self::Invalid { path, message } | Self::Database { path, message } => {
                write!(f, "{}: {message}", path.display())
            }
            Self::Locked { path } => write!(
                f,
                "{} is open in another window of the app; close it there first",
                path.display()
            ),
        }
    }
}

impl Error {
    /// What went wrong, without the path, which may hold the user's name
    /// (NF-13).
    pub fn reason(&self) -> String {
        match self {
            Self::Io { source, .. } => source.kind().to_string(),
            Self::Toml { message, .. }
            | Self::Json { message, .. }
            | Self::Invalid { message, .. }
            | Self::Database { message, .. } => message.clone(),
            Self::UnsupportedVersion {
                found, supported, ..
            } => format!("it has schema version {found}, and this app reads {supported}"),
            Self::NotAProject { .. } => "it is not a project".into(),
            Self::NotEmpty { .. } => "the folder is not empty".into(),
            Self::Locked { .. } => "it is open in another window of the app".into(),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Attach a path to an I/O error.
pub(crate) fn io(path: impl Into<PathBuf>) -> impl FnOnce(std::io::Error) -> Error {
    let path = path.into();
    move |source| Error::Io { path, source }
}
