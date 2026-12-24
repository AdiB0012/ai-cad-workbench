//! The projects the user opened last (ACW-96): the start page shows them,
//! and the project's name in the header opens the same list, so going on
//! with one takes one click.
//!
//! The list is the user's own and stays on this computer: it lives in the
//! library database in the app-data folder, never in a project, whose
//! folder is shared through git. So does the picture of each model, which
//! the window draws.
//!
//! Whether a folder still holds its project is asked off the command queue,
//! each folder on a thread of its own ([`crate::commands::Bench`]): a drive
//! that is not there can take many seconds to say so (NF-05, NF-06).

use std::fs;
use std::path::Path;
use std::sync::Arc;

use acw_store::{Library, Project, RecentRow};
use serde::Serialize;

use crate::workbench::Failure;

/// How many projects the list keeps.
pub const MOST: usize = 12;

/// The largest picture the list keeps, in bytes. The window's own are far
/// smaller.
pub const MAX_PICTURE_BYTES: usize = 1024 * 1024;

/// What every PNG file starts with.
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Whether a folder holds a project. It may take long to answer.
pub type HasProject = Arc<dyn Fn(&Path) -> bool + Send + Sync>;

/// The slice of the projects opened last.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct RecentView {
    /// The projects, the last opened first.
    pub items: Vec<RecentItem>,
    /// Why the list is not kept, while it is not.
    pub error: Option<String>,
}

/// A project on the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RecentItem {
    /// The project's folder, which names the entry in commands.
    pub folder: String,
    pub name: String,
    /// When it was last opened, as RFC 3339 in UTC.
    pub opened_at: String,
    /// When it was opened the time before, for a project opened since the
    /// app started: the start page of a project names its last session
    /// (F-901). The library keeps the last opening alone.
    pub opened_before: Option<String>,
    /// The SHA-256 of its picture, once it has one: a new one means that
    /// the picture is another.
    pub picture: Option<String>,
    /// The folder holds no project, or cannot be reached.
    pub missing: bool,
}

struct Entry {
    row: RecentRow,
    /// When it was opened before `row.opened_at`, where that is known.
    before: Option<String>,
    missing: bool,
    /// Which opening since the app started put it here, or 0: a look at
    /// the folder from before it says nothing any more.
    opening: u64,
    /// The library does not hold it as it is here, such as while the
    /// library still opens.
    unwritten: bool,
}

impl Entry {
    fn written(row: RecentRow) -> Self {
        Self {
            row,
            before: None,
            missing: false,
            opening: 0,
            unwritten: false,
        }
    }
}

/// A look at a folder of the list, which may take long to answer.
pub struct Look {
    pub folder: String,
    opening: u64,
    has_project: HasProject,
}

impl Look {
    /// Whether the folder holds its project now.
    pub fn there(&self) -> bool {
        (self.has_project)(Path::new(&self.folder))
    }
}

/// The projects opened last.
pub struct Recent {
    /// The last opened first.
    entries: Vec<Entry>,
    /// How many entries stay: [`MOST`], and one more while the user shows
    /// where one of them is now.
    most: usize,
    openings: u64,
    error: Option<String>,
    has_project: HasProject,
}

impl Default for Recent {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            most: MOST,
            openings: 0,
            error: None,
            has_project: Arc::new(Project::is_in),
        }
    }
}

impl Recent {
    pub fn view(&self) -> RecentView {
        RecentView {
            items: self
                .entries
                .iter()
                .map(|e| RecentItem {
                    folder: e.row.folder.clone(),
                    name: e.row.name.clone(),
                    opened_at: e.row.opened_at.clone(),
                    opened_before: e.before.clone(),
                    picture: e.row.picture.clone(),
                    missing: e.missing,
                })
                .collect(),
            error: self.error.clone(),
        }
    }

    /// Reads the list once the library is open, and writes the projects
    /// opened before that.
    pub fn load(&mut self, library: Result<&Library, &str>) {
        let read = library
            .map_err(str::to_string)
            .and_then(|library| self.read(library).map_err(|err| err.to_string()));
        match read {
            Ok(entries) => {
                self.entries = entries;
                self.error = None;
            }
            Err(why) => self.error = Some(why),
        }
    }

    fn read(&mut self, library: &Library) -> Result<Vec<Entry>, acw_store::Error> {
        // Writing a project opened meanwhile takes the place of its last opening.
        let last = library.recent_projects()?;
        for entry in self.entries.iter_mut().filter(|e| e.unwritten) {
            let known = last.iter().find(|row| row.key == entry.row.key);
            entry.before = entry
                .before
                .take()
                .or(known.map(|row| row.opened_at.clone()));
        }
        self.write(library)?;
        let rows = library.recent_projects()?.into_iter().take(MOST);
        Ok(rows
            .map(|row| {
                let opened = self.entries.iter().find(|e| e.row.key == row.key);
                Entry {
                    before: opened.and_then(|e| e.before.clone()),
                    ..Entry::written(row)
                }
            })
            .collect())
    }

    /// Puts the project that was just opened first. A list that cannot be
    /// written holds up no project: the slice says why.
    pub fn opened(&mut self, library: Result<&Library, &str>, project: &Project, at: &str) {
        // A path that is no text could not be opened again from the list.
        let Some(folder) = project.root().to_str() else {
            return;
        };
        let key = key_of(project.root());
        let known = self.entries.iter().position(|e| e.row.key == key);
        let known = known.map(|at| self.entries.remove(at).row);
        let (before, picture) =
            known.map_or((None, None), |row| (Some(row.opened_at), row.picture));
        self.entries.retain(|e| e.row.folder != folder);
        let row = RecentRow {
            key,
            folder: folder.to_string(),
            name: project.manifest.name.clone(),
            opened_at: at.to_string(),
            picture,
        };
        self.openings += 1;
        let unwritten = Entry {
            before,
            opening: self.openings,
            unwritten: true,
            ..Entry::written(row)
        };
        self.entries.insert(0, unwritten);
        self.entries.truncate(self.most);
        // While the library still opens, `load` writes it.
        if let Ok(library) = library {
            self.error = self.write(library).err().map(|err| err.to_string());
        }
    }

    /// Writes the entries the library lacks, the first opened first, so the
    /// last opened ends up on top there too.
    fn write(&mut self, library: &Library) -> Result<(), acw_store::Error> {
        let most = self.most;
        for entry in self.entries.iter_mut().rev().filter(|e| e.unwritten) {
            library.save_recent_project(&entry.row, most)?;
            entry.unwritten = false;
        }
        Ok(())
    }

    /// Takes a project off the list. Its folder stays as it is.
    pub fn remove(&mut self, library: Result<&Library, &str>, folder: &str) -> Result<(), Failure> {
        let at = self.find(folder)?;
        // Without a library there is no row either.
        if let Ok(library) = library {
            library.remove_recent_project(&self.entries[at].row.key)?;
        }
        self.entries.remove(at);
        Ok(())
    }

    /// The user shows where a project of the list is now, and it opens next.
    /// Until [`Recent::let_go`] a full list has room for one more, so it
    /// drops neither the old entry nor another one.
    pub fn hold(&mut self) {
        self.most = MOST + 1;
    }

    pub fn let_go(&mut self) {
        self.most = MOST;
        self.entries.truncate(MOST);
    }

    /// The user looked for the project of `from` and opened the one in
    /// `root`. If it has the same name it is the same project: the entry of
    /// `from` goes, and its picture and the time of its last session stay
    /// with the project. Another one leaves `from` on the list, still
    /// missing. The project is open, so a list that cannot be written is no
    /// failure: the slice says why.
    pub fn moved(&mut self, library: Result<&Library, &str>, from: &str, root: &Path) {
        let key = key_of(root);
        let (Ok(old), Some(new)) = (
            self.find(from),
            self.entries.iter().position(|e| e.row.key == key),
        ) else {
            return;
        };
        if new == old || self.entries[new].row.name != self.entries[old].row.name {
            return;
        }
        if let Ok(library) = library
            && let Err(err) = library.move_recent_project(&self.entries[old].row.key, &key)
        {
            self.error = Some(err.to_string());
            return;
        }
        let RecentRow {
            opened_at, picture, ..
        } = self.entries[old].row.clone();
        let entry = &mut self.entries[new];
        entry.row.picture = entry.row.picture.take().or(picture);
        entry.before = entry.before.take().or(Some(opened_at));
        self.entries.remove(old);
    }

    /// Keeps `png` as the picture of the project in `folder`. A project
    /// that was taken off the list keeps none.
    pub fn set_picture(
        &mut self,
        library: Result<&Library, &str>,
        folder: &str,
        png: &[u8],
    ) -> Result<(), Failure> {
        let (Ok(at), Ok(library)) = (self.find(folder), library) else {
            return Ok(());
        };
        let row = &mut self.entries[at].row;
        row.picture = Some(library.save_recent_picture(&row.key, png)?);
        Ok(())
    }

    /// The picture of the project in `folder`, as a PNG.
    pub fn picture(
        &self,
        library: Result<&Library, &str>,
        folder: &str,
    ) -> Result<Option<Vec<u8>>, Failure> {
        let at = self.find(folder)?;
        match library {
            Ok(library) => Ok(library.recent_picture(&self.entries[at].row.key)?),
            Err(_) => Ok(None),
        }
    }

    /// A look at the folder of each project, to find out which are gone.
    pub fn looks(&self) -> Vec<Look> {
        self.entries.iter().map(|e| self.look_at(e)).collect()
    }

    /// A look at `folder`, or the failure that says it is not on the list.
    pub fn look(&self, folder: &str) -> Result<Look, Failure> {
        self.find(folder).map(|at| self.look_at(&self.entries[at]))
    }

    fn look_at(&self, entry: &Entry) -> Look {
        Look {
            folder: entry.row.folder.clone(),
            opening: entry.opening,
            has_project: Arc::clone(&self.has_project),
        }
    }

    /// Whether what `look` found is news. It is not for a project that was
    /// opened since the look began, or that left the list.
    pub fn differs(&self, look: &Look, there: bool) -> bool {
        self.find(&look.folder).is_ok_and(|at| {
            self.entries[at].opening == look.opening && self.entries[at].missing == there
        })
    }

    pub fn set_missing(&mut self, folder: &str, missing: bool) {
        if let Ok(at) = self.find(folder) {
            self.entries[at].missing = missing;
        }
    }

    /// How the app finds out whether a folder holds a project.
    pub fn set_has_project(&mut self, has_project: HasProject) {
        self.has_project = has_project;
    }

    fn find(&self, folder: &str) -> Result<usize, Failure> {
        self.entries
            .iter()
            .position(|e| e.row.folder == folder)
            .ok_or_else(|| Failure::new("no_recent", "the project is not on the list"))
    }
}

/// The folder's real path, so a project opened over a link or with other
/// letters on Windows is the same entry.
fn key_of(root: &Path) -> String {
    fs::canonicalize(root)
        .unwrap_or_else(|_| root.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

/// Whether `bytes` can be a picture of the list: a PNG, and not too large.
pub fn check_picture(bytes: &[u8]) -> Result<(), Failure> {
    if !bytes.starts_with(PNG_SIGNATURE) {
        return Err(Failure::new("bad_picture", "the picture is not a PNG"));
    }
    if bytes.len() > MAX_PICTURE_BYTES {
        return Err(Failure::new("bad_picture", "the picture is too large"));
    }
    Ok(())
}

/// The failure of a project that is not where the list says.
pub fn missing(folder: &str) -> Failure {
    Failure::new("recent_missing", format!("{folder} holds no project"))
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    const AT: &str = "2026-12-23T19:00:00Z";
    const LATER: &str = "2026-12-24T08:00:00Z";
    const NOT_OPEN: Result<&Library, &str> = Err("the library is not open");

    fn project(dir: &TempDir, folder: &str, name: &str) -> Project {
        Project::create(&dir.path().join(folder), name).unwrap()
    }

    fn names(recent: &Recent) -> Vec<String> {
        recent.view().items.into_iter().map(|i| i.name).collect()
    }

    fn folder(project: &Project) -> &str {
        project.root().to_str().unwrap()
    }

    /// The list as the next start reads it, when no project is open yet.
    fn kept(recent: &Recent) -> RecentView {
        let mut view = recent.view();
        for item in &mut view.items {
            item.opened_before = None;
        }
        view
    }

    #[test]
    fn a_project_opened_before_the_library_is_written_once_it_is_open() {
        let dir = TempDir::new().unwrap();
        let library = Library::in_memory().unwrap();
        let mut last_time = Recent::default();
        for name in ["wheel", "wing"] {
            last_time.opened(Ok(&library), &project(&dir, name, name), AT);
        }
        let mut recent = Recent::default();
        let wheel = Project::open(&dir.path().join("wheel")).unwrap();
        for opened in [&project(&dir, "nose", "nose"), &wheel] {
            recent.opened(NOT_OPEN, opened, AT);
        }
        assert_eq!(names(&recent), ["wheel", "nose"]);
        assert_eq!(recent.view().error, None);
        recent.load(Ok(&library));
        assert_eq!(names(&recent), ["wheel", "nose", "wing"]);
        let mut again = Recent::default();
        again.load(Ok(&library));
        assert_eq!(again.view(), kept(&recent));
    }

    /// The start page of a project says when its last session was (F-901).
    #[test]
    fn a_project_knows_its_opening_before_this_one() {
        let dir = TempDir::new().unwrap();
        let library = Library::in_memory().unwrap();
        let before = |recent: &Recent| recent.view().items[0].opened_before.clone();
        let mut recent = Recent::default();
        let wing = project(&dir, "wing", "wing");
        recent.opened(Ok(&library), &wing, AT);
        assert_eq!(before(&recent), None);

        // The app starts again: nothing of the list is open yet.
        let mut again = Recent::default();
        again.load(Ok(&library));
        assert_eq!(before(&again), None);
        again.opened(Ok(&library), &wing, LATER);
        assert_eq!(before(&again).as_deref(), Some(AT));

        // Opened while the library still opens, it is the same.
        let library = Library::in_memory().unwrap();
        recent.load(Ok(&library));
        recent.opened(Ok(&library), &wing, AT);
        let mut early = Recent::default();
        early.opened(NOT_OPEN, &wing, LATER);
        assert_eq!(before(&early), None);
        early.load(Ok(&library));
        assert_eq!(before(&early).as_deref(), Some(AT));

        // Found in another folder, it is still the same project.
        let new = project(&dir, "new", "wing");
        let last = "2026-12-24T09:00:00Z";
        early.opened(Ok(&library), &new, last);
        early.moved(Ok(&library), folder(&wing), new.root());
        assert_eq!(names(&early), ["wing"]);
        assert_eq!(before(&early).as_deref(), Some(LATER));
    }

    #[test]
    fn a_list_that_cannot_be_kept_says_why_and_still_works() {
        let dir = TempDir::new().unwrap();
        let mut recent = Recent::default();
        recent.load(Err("the disk is full"));
        let wing = project(&dir, "wing", "wing");
        recent.opened(NOT_OPEN, &wing, AT);
        assert_eq!(recent.view().error.as_deref(), Some("the disk is full"));
        assert_eq!(names(&recent), ["wing"]);
        recent.set_picture(NOT_OPEN, folder(&wing), b"png").unwrap();
        assert_eq!(recent.picture(NOT_OPEN, folder(&wing)).unwrap(), None);
        recent.remove(NOT_OPEN, folder(&wing)).unwrap();
        assert!(names(&recent).is_empty());
        let gone = recent.remove(NOT_OPEN, folder(&wing)).unwrap_err();
        assert_eq!(gone.code, "no_recent");
    }

    #[test]
    fn the_list_is_short_and_holds_each_project_once() {
        let dir = TempDir::new().unwrap();
        let library = Library::in_memory().unwrap();
        let mut recent = Recent::default();
        for n in 0..MOST + 2 {
            let name = format!("p{n}");
            recent.opened(Ok(&library), &project(&dir, &name, &name), AT);
        }
        let first = Project::open(&dir.path().join("p5")).unwrap();
        recent.opened(Ok(&library), &first, AT);
        let listed = names(&recent);
        assert_eq!(listed.len(), MOST);
        assert_eq!(listed[..3], ["p5", "p13", "p12"]);
        assert_eq!(listed.last().unwrap(), "p2");
        let mut again = Recent::default();
        again.load(Ok(&library));
        assert_eq!(again.view(), kept(&recent));
    }

    #[test]
    fn a_moved_project_keeps_its_picture_and_another_one_takes_no_place() {
        let dir = TempDir::new().unwrap();
        let library = Library::in_memory().unwrap();
        let mut recent = Recent::default();
        let old = project(&dir, "old", "wing");
        let from = folder(&old).to_string();
        recent.opened(Ok(&library), &old, AT);
        recent.set_picture(Ok(&library), &from, b"png").unwrap();
        recent.set_missing(&from, true);

        // The user picked a project of another name: the wing is still gone.
        let other = project(&dir, "nose", "nose");
        recent.opened(Ok(&library), &other, AT);
        recent.moved(Ok(&library), &from, other.root());
        assert_eq!(names(&recent), ["nose", "wing"]);
        assert!(recent.view().items[1].missing);

        let new = project(&dir, "new", "wing");
        recent.opened(Ok(&library), &new, AT);
        recent.moved(Ok(&library), &from, new.root());
        assert_eq!(names(&recent), ["wing", "nose"]);
        let item = recent.view().items.remove(0);
        assert_eq!((item.folder.as_str(), item.missing), (folder(&new), false));
        assert!(item.picture.is_some());
        assert_eq!(
            recent.picture(Ok(&library), folder(&new)).unwrap().unwrap(),
            b"png"
        );
        let mut again = Recent::default();
        again.load(Ok(&library));
        assert_eq!(again.view(), kept(&recent));
    }

    /// The one that is gone is often the oldest, and a full list drops the
    /// oldest when another project opens.
    #[test]
    fn a_full_list_loses_nothing_while_a_project_is_looked_for() {
        for found in [0, 5] {
            let dir = TempDir::new().unwrap();
            let library = Library::in_memory().unwrap();
            let mut recent = Recent::default();
            for n in 0..MOST {
                let name = format!("p{n}");
                recent.opened(Ok(&library), &project(&dir, &name, &name), AT);
            }
            let name = format!("p{found}");
            let from = dir.path().join(&name).to_str().unwrap().to_string();
            recent.set_picture(Ok(&library), &from, b"png").unwrap();

            recent.hold();
            let new = project(&dir, "new", &name);
            recent.opened(Ok(&library), &new, AT);
            recent.moved(Ok(&library), &from, new.root());
            recent.let_go();
            let listed = names(&recent);
            assert_eq!(listed.len(), MOST);
            assert_eq!(listed[0], name);
            assert_eq!(listed.last().unwrap(), if found == 0 { "p1" } else { "p0" });
            assert_eq!(
                recent.picture(Ok(&library), folder(&new)).unwrap().unwrap(),
                b"png"
            );
            let mut again = Recent::default();
            again.load(Ok(&library));
            assert_eq!(again.view(), kept(&recent));

            // The user picked another project: the list is as long as ever.
            let from = dir.path().join("p1").to_str().unwrap().to_string();
            recent.hold();
            let other = project(&dir, "other", "other");
            recent.opened(Ok(&library), &other, AT);
            recent.moved(Ok(&library), &from, other.root());
            recent.let_go();
            assert_eq!(names(&recent).len(), MOST);
            let mut again = Recent::default();
            again.load(Ok(&library));
            assert_eq!(again.view(), kept(&recent));
        }
    }

    #[test]
    fn a_picture_is_a_png_of_a_small_size() {
        let png = |bytes: usize| [PNG_SIGNATURE, &vec![0; bytes]].concat();
        assert_eq!(check_picture(&png(2000)), Ok(()));
        for bad in [b"<svg>".to_vec(), Vec::new(), png(MAX_PICTURE_BYTES)] {
            assert_eq!(check_picture(&bad).unwrap_err().code, "bad_picture");
        }
    }
}
