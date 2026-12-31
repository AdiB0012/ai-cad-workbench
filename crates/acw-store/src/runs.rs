//! The runs of the assistant whose stages wait for the user, one file each in
//! `.acw/runs/` (F-215): what a run has built is in no project file before
//! the user accepts it (F-205), and outlives the app here. A file is named
//! after the run's conversation and written whole each time.
//!
//! What a file says is `acw-tools`' business.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::chats::is_id;
use crate::error::{Error, io};
use crate::files::write_atomic;
use crate::layout;
use crate::references::own_folder;

/// The file of the conversation `chat` in the project folder `root`.
fn path(root: &Path, chat: &str) -> Result<PathBuf, Error> {
    let dir = root.join(layout::ACW).join(layout::RUNS);
    if !is_id(chat) {
        return Err(Error::Invalid {
            path: dir,
            message: format!("\"{chat}\" names no conversation"),
        });
    }
    Ok(dir.join(format!("{chat}.json")))
}

/// Keeps `text` for the conversation `chat`, in the place of what was there.
pub fn write(root: &Path, chat: &str, text: &str) -> Result<(), Error> {
    let path = path(root, chat)?;
    // A link in the place of a folder could lead out of the project.
    own_folder(&root.join(layout::ACW))?;
    own_folder(&root.join(layout::ACW).join(layout::RUNS))?;
    write_atomic(&path, text)
}

/// What is kept for the conversation `chat`, if anything is. A file that is
/// there and cannot be read, such as one another program holds, is an error:
/// it may be read the next time.
pub fn read(root: &Path, chat: &str) -> Result<Option<Vec<u8>>, Error> {
    let path = path(root, chat)?;
    match fs::symlink_metadata(&path) {
        Ok(there) if there.is_file() => fs::read(&path).map(Some).map_err(io(path)),
        Err(err) if err.kind() != ErrorKind::NotFound => Err(io(path)(err)),
        _ => Ok(None),
    }
}

/// Nothing waits in the conversation `chat` any more.
pub fn remove(root: &Path, chat: &str) -> Result<(), Error> {
    let path = path(root, chat)?;
    match fs::remove_file(&path) {
        Err(err) if err.kind() != ErrorKind::NotFound => Err(io(path)(err)),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHAT: &str = "2026-12-31T10-00-00Z";

    #[test]
    fn a_run_is_kept_until_it_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert_eq!(read(root, CHAT).unwrap(), None);
        remove(root, CHAT).unwrap();
        write(root, CHAT, "one").unwrap();
        write(root, CHAT, "two").unwrap();
        write(root, "other", "three").unwrap();
        assert_eq!(read(root, CHAT).unwrap().as_deref(), Some(&b"two"[..]));
        remove(root, CHAT).unwrap();
        assert_eq!(read(root, CHAT).unwrap(), None);
        assert_eq!(read(root, "other").unwrap().as_deref(), Some(&b"three"[..]));
    }

    #[test]
    fn nothing_is_written_or_read_outside_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        for bad in ["", "../out", "a/b", "a.b"] {
            assert!(write(dir.path(), bad, "x").is_err(), "{bad}");
            assert!(read(dir.path(), bad).is_err(), "{bad}");
            assert!(remove(dir.path(), bad).is_err(), "{bad}");
        }
        assert!(!dir.path().join(layout::ACW).exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_not_followed() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let (root, outside) = (dir.path().join("project"), dir.path().join("outside"));
        fs::create_dir_all(root.join(layout::ACW)).unwrap();
        fs::create_dir(&outside).unwrap();
        let runs = root.join(layout::ACW).join(layout::RUNS);
        symlink(&outside, &runs).unwrap();
        assert!(write(&root, CHAT, "x").is_err());
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);

        fs::remove_file(&runs).unwrap();
        fs::create_dir(&runs).unwrap();
        let theirs = outside.join("theirs");
        fs::write(&theirs, "theirs").unwrap();
        symlink(&theirs, runs.join(format!("{CHAT}.json"))).unwrap();
        assert_eq!(read(&root, CHAT).unwrap(), None);
        write(&root, CHAT, "mine").unwrap();
        assert_eq!(fs::read_to_string(&theirs).unwrap(), "theirs");
    }
}
