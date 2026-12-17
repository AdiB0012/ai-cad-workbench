//! The crate's error type.

use std::fmt;

/// Everything that can go wrong in the app shell.
#[derive(Debug)]
pub enum Error {
    /// The command line holds an argument the app does not know.
    UnknownArgument(String),
    /// Tauri could not build or start the app.
    Tauri(tauri::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownArgument(arg) => {
                write!(f, "unknown argument {arg:?}; the only option is --smoke")
            }
            Self::Tauri(err) => write!(f, "the app could not start: {err}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::UnknownArgument(_) => None,
            Self::Tauri(err) => Some(err),
        }
    }
}

impl From<tauri::Error> for Error {
    fn from(err: tauri::Error) -> Self {
        Self::Tauri(err)
    }
}
