//! The logs the app keeps in a folder of its own, apart from any project,
//! and the mark of a running app.
//!
//! A [`SizedLog`] is a text file that cannot grow past its limit: a full
//! file becomes the older one, and the one before that goes. A [`RunMark`]
//! is there while the app runs. The system lets go of its lock when the app
//! ends, however it ends, so the next start can tell a run that ended as it
//! should from one that did not.
//!
//! What a line may hold is the caller's business: `acw-app` filters each
//! one before it comes here (NF-13).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::lock::Locked;

/// A text log with a size limit: the file itself and one older file, each
/// at most `limit` bytes, unless one entry alone is longer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SizedLog {
    path: PathBuf,
    limit: u64,
}

impl SizedLog {
    pub fn new(path: impl Into<PathBuf>, limit: u64) -> Self {
        Self {
            path: path.into(),
            limit,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The older file: `errors.log` becomes `errors.old.log`.
    pub fn older(&self) -> PathBuf {
        match self.path.extension() {
            Some(extension) => {
                let mut name = std::ffi::OsString::from("old.");
                name.push(extension);
                self.path.with_extension(name)
            }
            None => self.path.with_extension("old"),
        }
    }

    /// Adds `entry` in one write, so two running apps never mix their
    /// lines. The file is opened for this entry alone: no handle stands in
    /// the way when it is full.
    pub fn append(&self, entry: &str) -> io::Result<()> {
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder)?;
        }
        self.make_room(entry.len() as u64);
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?
            .write_all(entry.as_bytes())
    }

    /// Makes the file the older one if `more` bytes would take it past the
    /// limit. On Windows a file another program holds open may stay: it
    /// then grows until the next try.
    pub fn make_room(&self, more: u64) {
        let size = fs::metadata(&self.path).map_or(0, |file| file.len());
        if size > 0 && size.saturating_add(more) > self.limit {
            let _ = fs::rename(&self.path, self.older());
        }
    }

    /// The last `most` bytes of the log, the older file's included, from
    /// the start of a line. Empty when there is no log.
    pub fn tail(&self, most: usize) -> String {
        let mut bytes = last_bytes(&self.path, most).unwrap_or_default();
        if bytes.len() < most {
            let mut older = last_bytes(&self.older(), most - bytes.len()).unwrap_or_default();
            older.append(&mut bytes);
            bytes = older;
        }
        let whole = fs::metadata(&self.path).map_or(0, |f| f.len())
            + fs::metadata(self.older()).map_or(0, |f| f.len());
        let cut = whole > bytes.len() as u64;
        let start = match bytes.iter().position(|b| *b == b'\n') {
            Some(end) if cut => end + 1,
            _ => 0,
        };
        String::from_utf8_lossy(&bytes[start..]).into_owned()
    }
}

/// The last `most` bytes of the file at `path`.
fn last_bytes(path: &Path, most: usize) -> io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    let start = file.metadata()?.len().saturating_sub(most as u64);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(most as u64).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// What the name of a mark's file starts with.
const MARK: &str = "running-";

/// The mark of a running app: a locked file in the app's log folder.
#[derive(Debug)]
pub struct RunMark {
    file: Locked,
    path: PathBuf,
}

impl RunMark {
    /// Marks this app as running with the line `note`. Also answers what
    /// the marks say that earlier runs left behind: those of apps that did
    /// not get to [`RunMark::finish`]. Each is answered once, and gone.
    pub fn start(folder: &Path, note: &str) -> io::Result<(Self, Vec<String>)> {
        fs::create_dir_all(folder)?;
        let left = left_behind(folder);
        let process = std::process::id();
        let mut n = 0u32;
        let path = loop {
            let path = folder.join(match n {
                0 => format!("{MARK}{process}.txt"),
                n => format!("{MARK}{process}-{n}.txt"),
            });
            match File::create_new(&path) {
                Ok(_) => break path,
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists && n < 100 => n += 1,
                Err(err) => return Err(err),
            }
        };
        let file = Locked::wait(OpenOptions::new().read(true).write(true).open(&path)?)?;
        let mut mark = Self { file, path };
        mark.note(note)?;
        Ok((mark, left))
    }

    /// Adds a line to the mark, for the next start if this run does not
    /// end as it should.
    pub fn note(&mut self, line: &str) -> io::Result<()> {
        writeln!(self.file, "{line}")?;
        self.file.sync_data()
    }

    /// The app ends as it should: the mark goes.
    pub fn finish(self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Reads and removes the marks in `folder` that no running app holds. One
/// without a line is not counted: its app is just starting.
fn left_behind(folder: &Path) -> Vec<String> {
    let mut left = Vec::new();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with(MARK) {
            continue;
        }
        let path = entry.path();
        let Ok(file) = OpenOptions::new().read(true).write(true).open(&path) else {
            continue;
        };
        let Ok(mut file) = Locked::unless_held(file) else {
            continue;
        };
        let mut note = String::new();
        if file.read_to_string(&mut note).is_ok() && !note.trim().is_empty() {
            let _ = fs::remove_file(&path);
            left.push(note.trim_end().to_owned());
        }
    }
    left
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log(dir: &tempfile::TempDir, limit: u64) -> SizedLog {
        SizedLog::new(dir.path().join("logs/errors.log"), limit)
    }

    #[test]
    fn a_log_never_outgrows_its_limit_and_keeps_the_newest() {
        let dir = tempfile::tempdir().unwrap();
        let log = log(&dir, 100);
        for n in 0..50 {
            log.append(&format!("line {n:02} of many\n")).unwrap();
        }
        let size = |path: &Path| fs::metadata(path).unwrap().len();
        assert!(size(log.path()) <= 100 && size(&log.older()) <= 100);
        assert_eq!(log.older(), dir.path().join("logs/errors.old.log"));
        let tail = log.tail(1000);
        assert!(
            tail.ends_with("line 48 of many\nline 49 of many\n"),
            "{tail}"
        );
        // Both files, in the order they were written.
        assert!(tail.lines().count() > 6, "{tail}");
        assert!(tail.lines().is_sorted(), "{tail}");
    }

    #[test]
    fn a_tail_starts_with_a_whole_line() {
        let dir = tempfile::tempdir().unwrap();
        let log = log(&dir, 1000);
        assert_eq!(log.tail(100), "");
        log.append("first\nsecond\nthird\n").unwrap();
        assert_eq!(log.tail(100), "first\nsecond\nthird\n");
        assert_eq!(log.tail(10), "third\n");
        // The end of one character is no reason to fail.
        log.append("gr\u{fc}n\n").unwrap();
        assert_eq!(log.tail(6), "gr\u{fc}n\n".get(6..).unwrap_or_default());
    }

    #[test]
    fn an_entry_longer_than_the_limit_is_kept_whole() {
        let dir = tempfile::tempdir().unwrap();
        let log = log(&dir, 10);
        log.append("short\n").unwrap();
        let long = format!("{}\n", "x".repeat(50));
        log.append(&long).unwrap();
        assert_eq!(log.tail(1000), format!("short\n{long}"));
    }

    #[test]
    fn a_run_that_ends_as_it_should_leaves_no_mark() {
        let dir = tempfile::tempdir().unwrap();
        let (mark, left) = RunMark::start(dir.path(), "started").unwrap();
        assert_eq!(left, Vec::<String>::new());
        mark.finish();
        let (_mark, left) = RunMark::start(dir.path(), "started").unwrap();
        assert_eq!(left, Vec::<String>::new());
    }

    /// A dropped mark stands for a process that died: the system lets go
    /// of the lock and nothing removes the file.
    #[test]
    fn a_run_that_died_is_told_once_with_what_it_noted() {
        let dir = tempfile::tempdir().unwrap();
        let (mut mark, _) = RunMark::start(dir.path(), "started at noon").unwrap();
        mark.note("panicked in the plate").unwrap();
        drop(mark);
        let (next, left) = RunMark::start(dir.path(), "started again").unwrap();
        assert_eq!(left, ["started at noon\npanicked in the plate"]);
        next.finish();
        let (_mark, left) = RunMark::start(dir.path(), "third").unwrap();
        assert_eq!(left, Vec::<String>::new());
    }

    #[test]
    fn an_app_that_still_runs_is_not_taken_for_a_dead_one() {
        let dir = tempfile::tempdir().unwrap();
        let (running, _) = RunMark::start(dir.path(), "first window").unwrap();
        let (second, left) = RunMark::start(dir.path(), "second window").unwrap();
        assert_eq!(left, Vec::<String>::new());
        second.finish();
        running.finish();
    }
}
