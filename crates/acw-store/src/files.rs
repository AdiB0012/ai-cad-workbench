//! Writing and reading project files safely.

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::{Error, io};

/// Write `text` to `path` through a temporary file in the same folder, then
/// rename it into place, so a crash leaves the old file or the new one,
/// never half of one (architecture, "Data and storage").
///
/// The temporary file is `<name>.acw-tmp` beside the target. The project's
/// `.gitignore` leaves it out, and one writer at a time (AD-16) means one
/// name is enough. One that is there already, left by a crash or shipped
/// with a shared project, is removed first and never written through: it may
/// be a link to a file outside the project.
pub fn write_atomic(path: &Path, text: &str) -> Result<(), Error> {
    write_atomic_bytes(path, text.as_bytes())
}

/// [`write_atomic`] for bytes.
pub fn write_atomic_bytes(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let tmp = temp_path(path);
    let result = (|| {
        match fs::remove_file(&tmp) {
            Err(err) if err.kind() != ErrorKind::NotFound => return Err(io(&tmp)(err)),
            _ => {}
        }
        let mut file = fs::File::create_new(&tmp).map_err(io(&tmp))?;
        file.write_all(bytes).map_err(io(&tmp))?;
        file.sync_all().map_err(io(&tmp))?;
        fs::rename(&tmp, path).map_err(io(path))
    })();
    if result.is_err() {
        // Best effort: a failed write leaves no temporary file behind.
        let _ = fs::remove_file(&tmp);
        return result;
    }
    sync_folder(path);
    result
}

/// Flush the folder entry of a renamed file, so the rename itself survives a
/// power cut. Best effort: the rename has happened either way, and the
/// journal covers what a lost rename would drop (NF-08).
#[cfg(unix)]
fn sync_folder(path: &Path) {
    if let Some(dir) = path.parent()
        && let Ok(folder) = fs::File::open(dir)
    {
        let _ = folder.sync_all();
    }
}

/// Windows cannot open a folder as a file; its renames are flushed with the
/// file's own data.
#[cfg(not(unix))]
fn sync_folder(_path: &Path) {}

fn temp_path(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(TEMP_SUFFIX);
    path.with_file_name(name)
}

/// The suffix of a temporary file during a save.
pub const TEMP_SUFFIX: &str = ".acw-tmp";

/// Read a whole file as text.
pub fn read_text(path: &Path) -> Result<String, Error> {
    fs::read_to_string(path).map_err(io(path))
}

/// Pretty TOML. Structs keep their field order and maps are `BTreeMap`s, so
/// the same value always writes the same text.
pub fn to_toml<T: Serialize>(path: &Path, value: &T) -> Result<String, Error> {
    toml::to_string_pretty(value).map_err(|e| Error::Toml {
        path: path.to_path_buf(),
        message: e.to_string(),
    })
}

pub fn from_toml<T: DeserializeOwned>(path: &Path, text: &str) -> Result<T, Error> {
    toml::from_str(text).map_err(|e| Error::Toml {
        path: path.to_path_buf(),
        message: e.to_string(),
    })
}

/// Pretty JSON with keys in sorted order and a final newline.
pub fn to_json<T: Serialize>(path: &Path, value: &T) -> Result<String, Error> {
    // Going through serde_json::Value sorts every object's keys: without the
    // preserve_order feature its maps are BTreeMaps.
    let value = serde_json::to_value(value).map_err(|e| Error::Json {
        path: path.to_path_buf(),
        message: e.to_string(),
    })?;
    let mut text = serde_json::to_string_pretty(&value).map_err(|e| Error::Json {
        path: path.to_path_buf(),
        message: e.to_string(),
    })?;
    text.push('\n');
    Ok(text)
}

pub fn from_json<T: DeserializeOwned>(path: &Path, text: &str) -> Result<T, Error> {
    serde_json::from_str(text).map_err(|e| Error::Json {
        path: path.to_path_buf(),
        message: e.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_rename_keeps_the_old_file_and_removes_the_temporary_one() {
        let dir = tempfile::tempdir().unwrap();
        // A folder in the target's place: the rename cannot replace it.
        let target = dir.path().join("project.toml");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("inside"), "kept").unwrap();

        let err = write_atomic(&target, "new text").unwrap_err();
        assert!(matches!(err, Error::Io { .. }), "{err:?}");
        assert_eq!(fs::read_to_string(target.join("inside")).unwrap(), "kept");
        assert!(!dir.path().join("project.toml.acw-tmp").exists());
    }

    #[test]
    fn a_temporary_file_a_crash_left_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("project.toml");
        fs::write(
            dir.path().join("project.toml.acw-tmp"),
            "a longer half of a save",
        )
        .unwrap();
        write_atomic(&target, "new").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "new");
        assert!(!dir.path().join("project.toml.acw-tmp").exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_the_temporary_file_s_place_is_not_written_through() {
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("outside.txt");
        fs::write(&outside, "kept").unwrap();
        let target = dir.path().join("project.toml");
        std::os::unix::fs::symlink(&outside, dir.path().join("project.toml.acw-tmp")).unwrap();
        write_atomic(&target, "new").unwrap();
        assert_eq!(fs::read_to_string(&outside).unwrap(), "kept");
        assert_eq!(fs::read_to_string(&target).unwrap(), "new");
        assert!(!fs::symlink_metadata(&target).unwrap().is_symlink());
    }

    #[test]
    fn a_write_into_a_missing_folder_fails_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("missing/project.toml");
        assert!(matches!(write_atomic(&target, "x"), Err(Error::Io { .. })));
        assert!(!dir.path().join("missing").exists());
    }

    #[test]
    fn a_write_replaces_the_whole_file() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("params.toml");
        fs::write(&target, "a much longer old text than the new one\n").unwrap();
        write_atomic(&target, "short\n").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "short\n");
        assert!(!dir.path().join("params.toml.acw-tmp").exists());
    }
}
