//! A file that waits while the geometry worker reads it and that the app does
//! not keep: the maker's STEP file and the datasheet a component of the
//! library is filled in from (F-403; architecture, "A component from its
//! files"). It belongs to no project, so it lies in the app's own cache
//! folder, in `.cache/import/` and named by its hash, as the files of a
//! project do ([`crate::references`]). It goes when [`Waiting`] does.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::error::Error;
use crate::files::write_atomic_bytes;
use crate::layout;
use crate::references::{own_folder, sha256_hex};

/// How old a file is before it counts as left by a crash.
const LEFT: Duration = Duration::from_secs(24 * 60 * 60);

/// A copy of the user's file in the app's cache folder.
#[derive(Debug)]
pub struct Waiting {
    folder: PathBuf,
    file: String,
}

impl Waiting {
    /// Puts `bytes` into the cache of the app at `app_cache`, under a name
    /// that ends in `extension`.
    pub fn put(app_cache: &Path, extension: &str, bytes: &[u8]) -> Result<Self, Error> {
        let folder = app_cache.join(layout::CACHE).join(layout::IMPORT_CACHE);
        own_folder(&folder)?;
        sweep(&folder);
        let file = format!("{}.{extension}", sha256_hex(bytes));
        write_atomic_bytes(&folder.join(&file), bytes)?;
        Ok(Self { folder, file })
    }

    /// Its name, as the worker is asked for it.
    pub fn file(&self) -> &str {
        &self.file
    }

    /// The folder it lies in.
    pub fn folder(&self) -> &Path {
        &self.folder
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        // One that stays goes with the next file, a day later.
        let _ = std::fs::remove_file(self.folder.join(&self.file));
    }
}

/// The folder the worker draws a datasheet's pages into for the app at
/// `app_cache`, made and without what a crash left there.
pub fn page_folder(app_cache: &Path) -> Result<PathBuf, Error> {
    let folder = app_cache.join(layout::CACHE).join(layout::PAGE_CACHE);
    own_folder(&folder)?;
    sweep(&folder);
    Ok(folder)
}

/// Removes the files of `folder` that a crash left.
fn sweep(folder: &Path) {
    let now = SystemTime::now();
    let old = |path: &Path| {
        std::fs::symlink_metadata(path)
            .ok()
            .filter(std::fs::Metadata::is_file)
            .and_then(|there| now.duration_since(there.modified().ok()?).ok())
            .is_some_and(|age| age > LEFT)
    };
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if old(&path) {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_lies_in_the_cache_while_it_is_needed() {
        let dir = tempfile::tempdir().unwrap();
        let waiting = Waiting::put(dir.path(), "pdf", b"%PDF-1.4").unwrap();
        assert_eq!(waiting.folder(), dir.path().join(".cache").join("import"));
        assert!(waiting.file().ends_with(".pdf"));
        assert_eq!(waiting.file().len(), 64 + 4);
        let path = waiting.folder().join(waiting.file());
        assert_eq!(std::fs::read(&path).unwrap(), b"%PDF-1.4");
        drop(waiting);
        assert!(!path.exists());
    }

    #[test]
    fn what_a_crash_left_goes_after_a_day() {
        let dir = tempfile::tempdir().unwrap();
        let folder = page_folder(dir.path()).unwrap();
        assert!(folder.ends_with(".cache/page"));
        let (old, new) = (folder.join("old.png"), folder.join("new.png"));
        for path in [&old, &new] {
            std::fs::write(path, b"x").unwrap();
        }
        let days_ago = SystemTime::now() - 2 * LEFT;
        std::fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(days_ago)
            .unwrap();
        page_folder(dir.path()).unwrap();
        assert!(!old.exists());
        assert!(new.exists());
    }
}
