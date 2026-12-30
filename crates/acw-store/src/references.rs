//! The files a project brought in: `references/`, and the files that wait in
//! `.cache/import/` until the user says to keep them (F-700, F-709;
//! architecture, "Files brought in").
//!
//! A file is named by the SHA-256 of its bytes and by what it is
//! ([`Format`]), so two of one content are one, and a name can point at
//! nothing else on the computer. `references.lock` says which of them the
//! project uses ([`crate::project::Project::read_references`]).
//!
//! - [`stage`] puts a file the user picked into the cache. Nothing of the
//!   project changes.
//! - [`keep`] copies it from there into `references/`, before the change
//!   that uses it is saved, and [`put_back`] takes it out again when that
//!   change is refused.
//! - [`tidy`] runs when a project opens. A file the lock does not list goes
//!   back to the cache, and one it lists comes back from there, so an undo,
//!   or another branch of the project in git, loses nothing at once.
//!
//! Git leaves out every file here but those the user said may be passed on:
//! [`write_ignore`] names them in `references/.gitignore` (F-709). It must
//! not change one either, since a changed file is not the one its name says:
//! `references/.gitattributes` tells it so.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use acw_core::ReferenceFile;
use acw_core::reference::{Format, MAX_BYTES};
use sha2::{Digest, Sha256};

use crate::error::{Error, io};
use crate::files::{TEMP_SUFFIX, read_text, write_atomic, write_atomic_bytes};
use crate::layout;
use crate::versions::Used;

/// The most bytes that wait in the cache. When a project opens, the oldest
/// files past it go.
const WAITING_BYTES: u64 = 256 * 1024 * 1024;

/// How `references/.gitignore` starts. A file of that name without this line
/// is the user's own and is left alone.
const IGNORE_HEAD: &str = "\
# Written by AI CAD Workbench. Git leaves out the files here, but for those that may be passed on.
";

/// `references/.gitattributes`. Git for Windows would otherwise turn the line
/// ends of a STEP file, which is text.
const ATTRIBUTES: &str = "\
# Written by AI CAD Workbench. Each file is named by its content, so git must not change its line ends.
* -text
";

/// The project's folder of files it brought in.
pub fn folder(root: &Path) -> PathBuf {
    root.join(layout::REFERENCES)
}

/// The folder of the files that wait.
pub fn waiting(root: &Path) -> PathBuf {
    root.join(layout::CACHE).join(layout::IMPORT_CACHE)
}

/// Puts `bytes` into the cache and gives the name they have there and will
/// have in `references/`.
pub fn stage(root: &Path, format: Format, bytes: &[u8]) -> Result<String, Error> {
    let file = format!("{}.{}", sha256_hex(bytes), format.extension());
    place(&waiting(root), &file, bytes)?;
    Ok(file)
}

/// The bytes of `file`, in `references/` or, until it is kept, in the cache.
/// `None` when neither has it. A link is not followed. A copy that is not
/// what its name says gives way to a good one, and is refused without one.
pub fn read(root: &Path, file: &str) -> Result<Option<Vec<u8>>, Error> {
    match bytes_in(&folder(root), file) {
        Ok(Some(bytes)) => Ok(Some(bytes)),
        kept => match bytes_in(&waiting(root), file) {
            Ok(Some(bytes)) => Ok(Some(bytes)),
            waits => kept.and(waits),
        },
    }
}

/// Copies `file` from the cache into `references/`, also over a copy there
/// that is no longer what its name says. `true` when it was not there yet.
/// An error when neither has it.
pub fn keep(root: &Path, file: &str) -> Result<bool, Error> {
    let kept = folder(root);
    if bytes_in(&kept, file).is_ok_and(|there| there.is_some()) {
        return Ok(false);
    }
    let Some(bytes) = bytes_in(&waiting(root), file)? else {
        return Err(Error::Invalid {
            path: kept,
            message: "the file is no longer there; pick it again".into(),
        });
    };
    guard(root)?;
    place(&kept, file, &bytes)?;
    Ok(true)
}

/// Takes `file` out of `references/` again. It waits in the cache as before.
pub fn put_back(root: &Path, file: &str) -> Result<(), Error> {
    if Format::of(file).is_none() {
        return Ok(());
    }
    let (kept, cache) = (folder(root), waiting(root));
    let (from, to) = (kept.join(file), cache.join(file));
    if !is_folder(&kept) || !is_file(&from) {
        return Ok(());
    }
    if bytes_in(&cache, file).is_ok_and(|there| there.is_some()) {
        return fs::remove_file(&from).map_err(io(&from));
    }
    own_folder(&cache)?;
    fs::rename(&from, &to).map_err(io(&from))
}

/// Brings `references/` in line with the `listed` files of the lock and
/// those the kept versions use (F-114). The result names the listed ones the
/// project lacks, or has no good copy of: one that may not be passed on is
/// not in a clone, for example.
pub fn tidy(root: &Path, listed: &BTreeSet<String>) -> Result<Vec<String>, Error> {
    let kept = folder(root);
    let used = crate::versions::references(root);
    let mut wanted: BTreeSet<&str> = used.files.keys().map(String::as_str).collect();
    wanted.extend(listed.iter().map(String::as_str));
    for file in names_in(&kept)? {
        if !used.any && !wanted.contains(file.as_str()) {
            put_back(root, &file)?;
        }
    }
    let mut lacking = Vec::new();
    for file in missing(root, wanted.into_iter()) {
        match bytes_in(&waiting(root), file) {
            Ok(Some(bytes)) if own_folder(&kept).is_ok() => {
                guard(root)?;
                place(&kept, file, &bytes)?;
            }
            _ if listed.contains(file) => lacking.push(file.to_string()),
            _ => {}
        }
    }
    forget_oldest(&waiting(root), WAITING_BYTES)?;
    Ok(lacking)
}

/// The `listed` files that `references/` has no good copy of.
pub fn missing<'f>(root: &Path, listed: impl Iterator<Item = &'f str>) -> Vec<&'f str> {
    let kept = folder(root);
    listed
        .filter(|file| !bytes_in(&kept, file).is_ok_and(|there| there.is_some()))
        .collect()
}

/// Makes `references/` ready for a file: git leaves all of them out until
/// [`write_ignore`] names one, and changes none. So no moment has a file git
/// may take that nobody said may be passed on, also after an undo or a crash.
fn guard(root: &Path) -> Result<(), Error> {
    let kept = folder(root);
    own_folder(&kept)?;
    let attributes = kept.join(layout::GITATTRIBUTES);
    if fs::symlink_metadata(&attributes).is_err() {
        write_atomic(&attributes, ATTRIBUTES)?;
    }
    let ignore = kept.join(layout::GITIGNORE);
    if fs::symlink_metadata(&ignore).is_err() {
        write_atomic(&ignore, &ignored(std::iter::empty()))?;
    } else if is_file(&ignore) {
        // One of an older app leaves out fewer kinds of files.
        let before = read_text(&ignore)?;
        let shared = before.lines().filter_map(|line| line.strip_prefix("!/"));
        let now = ignored(shared.filter(|file| Format::of(file).is_some()));
        if before.starts_with(IGNORE_HEAD) && before != now {
            write_atomic(&ignore, &now)?;
        }
    }
    Ok(())
}

/// What `references/.gitignore` says when only the files `shared` may be
/// passed on.
fn ignored<'f>(shared: impl Iterator<Item = &'f str>) -> String {
    let mut text = String::from(IGNORE_HEAD);
    for format in Format::ALL {
        let _ = writeln!(text, "/*.{}", format.extension());
    }
    for file in shared {
        // Only a name made of digits and letters gets here (`Format::of`).
        let _ = writeln!(text, "!/{file}");
    }
    text
}

/// Writes `references/.gitignore`: every file but those that may be passed
/// on. A project without files and without the folder gets none. A
/// `.gitignore` the user wrote there is left alone.
///
/// The `records` are the project's. A file only the kept versions use stays
/// passed on, and never becomes it: the user may have taken that back since
/// the version was kept (F-114).
pub fn write_ignore<'f>(
    root: &Path,
    records: impl Iterator<Item = (&'f str, &'f ReferenceFile)>,
    kept: &Used,
) -> Result<(), Error> {
    let records: BTreeMap<&str, &ReferenceFile> = records.collect();
    if records.is_empty() && !is_folder(&folder(root)) {
        return Ok(());
    }
    guard(root)?;
    let path = folder(root).join(layout::GITIGNORE);
    if !is_file(&path) {
        return Ok(());
    }
    let before = read_text(&path)?;
    if !before.starts_with(IGNORE_HEAD) {
        return Ok(());
    }
    let shared = records.iter().filter(|(_, record)| record.may_share);
    let mut shared: BTreeSet<&str> = shared.map(|(file, _)| *file).collect();
    let there = before.lines().filter_map(|line| line.strip_prefix("!/"));
    let there = there.filter(|file| Format::of(file).is_some());
    shared.extend(there.filter(|file| !records.contains_key(file) && kept.shares(file)));
    write_atomic(&path, &ignored(shared.into_iter()))
}

/// The SHA-256 of `bytes` as lowercase hex.
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

/// Whether `path` is a file, and no link to one.
pub(crate) fn is_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|there| there.is_file())
}

/// Whether `path` is a folder, and no link to one: a shared project could
/// otherwise have the app take files out of another one.
pub(crate) fn is_folder(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|there| there.is_dir())
}

/// Makes `dir`, or refuses one that is a link: a shared project could
/// otherwise have the app write outside it.
pub(crate) fn own_folder(dir: &Path) -> Result<(), Error> {
    if fs::symlink_metadata(dir).is_ok_and(|there| !there.is_dir()) {
        return Err(Error::Invalid {
            path: dir.to_path_buf(),
            message: "it is not a folder of the project".into(),
        });
    }
    fs::create_dir_all(dir).map_err(io(dir))
}

/// Writes `file` into `dir`, unless the very same bytes are there.
fn place(dir: &Path, file: &str, bytes: &[u8]) -> Result<(), Error> {
    if bytes_in(dir, file).is_ok_and(|there| there.is_some()) {
        return Ok(());
    }
    own_folder(dir)?;
    write_atomic_bytes(&dir.join(file), bytes)
}

/// The bytes of `file` in `dir`, when it is there. An error when they are not
/// what its name says.
fn bytes_in(dir: &Path, file: &str) -> Result<Option<Vec<u8>>, Error> {
    let path = dir.join(file);
    if Format::of(file).is_none() || !is_folder(dir) || !is_file(&path) {
        return Ok(None);
    }
    let wrong = |message: &str| Error::Invalid {
        path: path.clone(),
        message: message.into(),
    };
    let mut bytes = Vec::new();
    fs::File::open(&path)
        .and_then(|open| open.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(io(&path))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(wrong("the file is larger than 64 MB"));
    }
    if !file.starts_with(&sha256_hex(&bytes)) {
        return Err(wrong(
            "the file is not the one that was brought in; pick it again",
        ));
    }
    Ok(Some(bytes))
}

/// The files of `dir` that are named as [`stage`] names them. A link to a
/// folder has none.
fn names_in(dir: &Path) -> Result<Vec<String>, Error> {
    if !is_folder(dir) {
        return Ok(Vec::new());
    }
    let entries = fs::read_dir(dir).map_err(io(dir))?;
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| Format::of(name).is_some())
        .collect();
    names.sort();
    Ok(names)
}

/// Deletes the oldest files that wait in `dir` until the rest has `most`
/// bytes, and what a crash left half written.
fn forget_oldest(dir: &Path, most: u64) -> Result<(), Error> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(());
    };
    let mut waiting: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if name.ends_with(TEMP_SUFFIX) {
            let _ = fs::remove_file(&path);
        } else if Format::of(&name).is_some()
            && let Ok(there) = fs::symlink_metadata(&path)
        {
            let since = there.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            waiting.push((since, there.len(), path));
        }
    }
    waiting.sort();
    let mut total: u64 = waiting.iter().map(|(_, bytes, _)| bytes).sum();
    for (_, bytes, path) in waiting {
        if total <= most {
            break;
        }
        fs::remove_file(&path).map_err(io(&path))?;
        total -= bytes;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(may_share: bool) -> ReferenceFile {
        ReferenceFile {
            name: "motor.step".into(),
            bytes: 5,
            pixels: None,
            source: None,
            license: None,
            may_share,
        }
    }

    #[test]
    fn a_picked_file_waits_in_the_cache_until_it_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let file = stage(root, Format::Step, b"motor").unwrap();
        assert_eq!(Format::of(&file), Some(Format::Step));
        assert!(!folder(root).exists(), "nothing of the project changed");
        assert_eq!(read(root, &file).unwrap().unwrap(), b"motor");
        assert!(keep(root, &file).unwrap());
        assert!(!keep(root, &file).unwrap(), "it is there already");
        assert_eq!(fs::read(folder(root).join(&file)).unwrap(), b"motor");
        // A change that was refused takes it out again.
        put_back(root, &file).unwrap();
        assert_eq!(missing(root, [file.as_str()].into_iter()), [&file]);
        assert_eq!(read(root, &file).unwrap().unwrap(), b"motor");
    }

    #[test]
    fn nothing_but_a_hash_names_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("car");
        fs::create_dir(&root).unwrap();
        fs::write(dir.path().join("secret.step"), "s").unwrap();
        for name in ["../secret.step", "../../secret.step", "motor.step", ""] {
            assert!(read(&root, name).unwrap().is_none(), "{name}");
            assert!(keep(&root, name).is_err(), "{name}");
            put_back(&root, name).unwrap();
        }
        assert!(dir.path().join("secret.step").exists());
    }

    #[test]
    fn a_file_that_is_not_what_its_name_says_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let file = stage(root, Format::Stl, b"wheel").unwrap();
        keep(root, &file).unwrap();
        let path = folder(root).join(&file);
        fs::write(&path, "other").unwrap();
        // While a good copy waits, that one counts, and takes its place.
        assert_eq!(read(root, &file).unwrap().unwrap(), b"wheel");
        assert!(keep(root, &file).unwrap());
        assert_eq!(fs::read(&path).unwrap(), b"wheel");
        fs::write(&path, "other").unwrap();
        fs::remove_dir_all(waiting(root)).unwrap();
        let err = read(root, &file).unwrap_err().to_string();
        assert!(err.contains("pick it again"), "{err}");
        // The project lacks it, until it is picked again.
        let listed = BTreeSet::from([file.clone()]);
        assert_eq!(tidy(root, &listed).unwrap(), std::slice::from_ref(&file));
        assert!(keep(root, &file).is_err());
        stage(root, Format::Stl, b"wheel").unwrap();
        assert!(tidy(root, &listed).unwrap().is_empty());
        assert_eq!(fs::read(&path).unwrap(), b"wheel");
        // A changed copy never takes the place of a good one that waits.
        fs::write(&path, "other").unwrap();
        put_back(root, &file).unwrap();
        assert_eq!(read(root, &file).unwrap().unwrap(), b"wheel");
    }

    #[test]
    fn opening_brings_the_folder_in_line_with_the_lock() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let used = stage(root, Format::Step, b"used").unwrap();
        let unused = stage(root, Format::Step, b"unused").unwrap();
        keep(root, &unused).unwrap();
        fs::write(folder(root).join("notes.txt"), "the user's own").unwrap();
        let nowhere = format!("{}.stl", "ab".repeat(32));
        let listed = BTreeSet::from([used.clone(), nowhere.clone()]);
        assert_eq!(tidy(root, &listed).unwrap(), [nowhere]);
        assert_eq!(
            names_in(&folder(root)).unwrap(),
            std::slice::from_ref(&used)
        );
        assert!(folder(root).join("notes.txt").exists());
        // Another branch of the project still finds what this one left out.
        let other = BTreeSet::from([unused.clone()]);
        assert!(tidy(root, &other).unwrap().is_empty());
        assert_eq!(names_in(&folder(root)).unwrap(), [unused]);
        assert_eq!(read(root, &used).unwrap().unwrap(), b"used");
    }

    #[test]
    fn the_oldest_files_that_wait_go_first() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut files = Vec::new();
        for (age, content) in [(30, "aaaa"), (20, "bbbb"), (10, "cccc")] {
            let file = stage(root, Format::Stl, content.as_bytes()).unwrap();
            let since = SystemTime::now() - std::time::Duration::from_secs(age);
            let open = fs::File::options()
                .write(true)
                .open(waiting(root).join(&file))
                .unwrap();
            open.set_modified(since).unwrap();
            files.push(file);
        }
        fs::write(waiting(root).join("x.step.acw-tmp"), "half").unwrap();
        forget_oldest(&waiting(root), 8).unwrap();
        let mut rest = files[1..].to_vec();
        rest.sort();
        assert_eq!(names_in(&waiting(root)).unwrap(), rest);
        assert!(!waiting(root).join("x.step.acw-tmp").exists());
    }

    /// What git makes of it is in `tests/references_in_git.rs`.
    #[test]
    fn git_leaves_out_all_but_what_may_be_passed_on() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (own, theirs) = (record(true), record(false));
        let path = folder(root).join(".gitignore");
        // A project that never brought a file in gets no folder.
        write_ignore(root, std::iter::empty(), &Used::default()).unwrap();
        assert!(!folder(root).exists());
        let both = [("own.step", &own), ("theirs.step", &theirs)];
        write_ignore(root, both.into_iter(), &Used::default()).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let all = "/*.step\n/*.stl\n/*.3mf\n/*.obj\n/*.svg\n/*.dxf\n\
                   /*.png\n/*.jpg\n/*.webp\n";
        assert_eq!(text, format!("{IGNORE_HEAD}{all}!/own.step\n"));
        write_ignore(root, std::iter::empty(), &Used::default()).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text, format!("{IGNORE_HEAD}{all}"));
        // A project of an older app learns the new kinds before a file comes in.
        let share = format!("!/{}.png\n", "ab".repeat(32));
        fs::write(&path, format!("{IGNORE_HEAD}/*.step\n/*.png\n{share}")).unwrap();
        guard(root).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text, format!("{IGNORE_HEAD}{all}{share}"));
        // The user's own stay.
        let attributes = folder(root).join(".gitattributes");
        fs::write(&path, "*.stl\n").unwrap();
        fs::write(&attributes, "* binary\n").unwrap();
        write_ignore(root, both.into_iter(), &Used::default()).unwrap();
        guard(root).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "*.stl\n");
        assert_eq!(fs::read_to_string(&attributes).unwrap(), "* binary\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_folder_or_file_is_never_used() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("car");
        let outside = dir.path().join("outside");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&outside).unwrap();
        let file = stage(&root, Format::Step, b"motor").unwrap();
        std::os::unix::fs::symlink(&outside, folder(&root)).unwrap();
        let err = keep(&root, &file).unwrap_err();
        assert!(matches!(err, Error::Invalid { .. }), "{err:?}");
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
        // Nor does it take a file out of what may be another project.
        fs::write(outside.join(&file), b"motor").unwrap();
        let other = stage(&root, Format::Step, b"other").unwrap();
        assert!(tidy(&root, &BTreeSet::new()).unwrap().is_empty());
        put_back(&root, &file).unwrap();
        let listed = BTreeSet::from([file.clone(), other]);
        assert_eq!(tidy(&root, &listed).unwrap().len(), 2);
        assert_eq!(names_in(&outside).unwrap(), std::slice::from_ref(&file));
        fs::remove_file(outside.join(&file)).unwrap();
        fs::remove_file(folder(&root)).unwrap();
        // A link in the file's place is replaced, not written through.
        fs::create_dir(folder(&root)).unwrap();
        fs::write(outside.join("theirs"), "kept").unwrap();
        std::os::unix::fs::symlink(outside.join("theirs"), folder(&root).join(&file)).unwrap();
        assert!(keep(&root, &file).unwrap());
        assert_eq!(fs::read_to_string(outside.join("theirs")).unwrap(), "kept");
        assert!(is_file(&folder(&root).join(&file)));
    }
}
