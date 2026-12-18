//! The app's own settings, apart from any project: `settings.json` in the
//! app's config folder (docs/architecture.md, "Files"). Local-only mode
//! lives here (F-304). No secret does: keys stay in the OS keychain
//! (F-306).

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::workbench::Failure;

/// The settings file's name in the app's config folder.
pub const FILE: &str = "settings.json";

/// The version of the file's layout.
const SCHEMA_VERSION: u32 = 1;

/// The app's own settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppSettings {
    pub schema_version: u32,
    /// No network traffic except to this computer (F-304).
    pub local_only: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            local_only: false,
        }
    }
}

/// The settings as read at start, and why they could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    pub settings: AppSettings,
    /// Set when the file exists but cannot be read. The app then starts in
    /// local-only mode, so a damaged file never turns the mode off.
    pub unreadable: Option<String>,
}

/// Reads the settings in `folder`. No file gives the defaults; a file that
/// cannot be read gives local-only mode, and says why.
pub fn load(folder: &Path) -> Loaded {
    let path = folder.join(FILE);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        // No file yet: the defaults. Windows also says "not found" when the
        // folder is a file, so that case fails closed as on other systems.
        Err(err) if err.kind() == std::io::ErrorKind::NotFound && !folder.is_file() => {
            return Loaded {
                settings: AppSettings::default(),
                unreadable: None,
            };
        }
        Err(err) => return fail_closed(format!("{}: {err}", path.display())),
    };
    match serde_json::from_str::<AppSettings>(&text) {
        Ok(settings) if settings.schema_version == SCHEMA_VERSION => Loaded {
            settings,
            unreadable: None,
        },
        Ok(settings) => fail_closed(format!(
            "{} has layout version {}, and this app reads {SCHEMA_VERSION}",
            path.display(),
            settings.schema_version
        )),
        Err(err) => fail_closed(format!("{}: {err}", path.display())),
    }
}

fn fail_closed(reason: String) -> Loaded {
    Loaded {
        settings: AppSettings {
            local_only: true,
            ..AppSettings::default()
        },
        unreadable: Some(reason),
    }
}

/// Writes `settings` to `folder`, through a temporary file.
pub fn save(folder: &Path, settings: &AppSettings) -> Result<(), Failure> {
    fs::create_dir_all(folder).map_err(|err| Failure::new("io", err.to_string()))?;
    let text = serde_json::to_string_pretty(settings)
        .map_err(|err| Failure::new("io", err.to_string()))?;
    acw_store::files::write_atomic(&folder.join(FILE), &format!("{text}\n"))
        .map_err(|err| Failure::new("io", err.to_string()))
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn settings_start_from_the_defaults_and_keep_what_was_saved() {
        let dir = TempDir::new().unwrap();
        let folder = dir.path().join("config");
        assert_eq!(
            load(&folder),
            Loaded {
                settings: AppSettings::default(),
                unreadable: None
            }
        );
        let on = AppSettings {
            local_only: true,
            ..AppSettings::default()
        };
        save(&folder, &on).unwrap();
        assert_eq!(load(&folder).settings, on);
        let text = fs::read_to_string(folder.join(FILE)).unwrap();
        assert_eq!(
            text,
            "{\n  \"schema_version\": 1,\n  \"local_only\": true\n}\n"
        );
    }

    #[test]
    fn a_file_that_cannot_be_read_starts_the_app_in_local_only_mode() {
        let dir = TempDir::new().unwrap();
        for text in [
            "{ not json",
            "{\"schema_version\": 1}",
            "{\"schema_version\": 2, \"local_only\": false}",
            "{\"schema_version\": 1, \"local_only\": false, \"extra\": 1}",
        ] {
            fs::write(dir.path().join(FILE), text).unwrap();
            let loaded = load(dir.path());
            assert!(loaded.settings.local_only, "{text}");
            assert!(loaded.unreadable.is_some(), "{text}");
        }
    }
}
