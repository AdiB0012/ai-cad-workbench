//! The projects opened last, for the start page and the project menu
//! (ACW-96). They are the user's own: a project's folder is shared through
//! git, so nothing of this goes into it.
//!
//! A project is known by the real path of its folder, so a folder reached
//! in two ways is listed once. The picture of its model is a PNG in the same
//! row: it goes when the row goes.

use rusqlite::{OptionalExtension, params};
use sha2::{Digest, Sha256};

use super::{Library, database};
use crate::chats::hex;
use crate::error::Error;

/// One row of the recent projects table, without its picture's bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentRow {
    /// The folder's real path, which says whether two folders are one.
    pub key: String,
    /// The folder as the user opened it.
    pub folder: String,
    pub name: String,
    /// When it was last opened, as RFC 3339 in UTC.
    pub opened_at: String,
    /// The SHA-256 of its picture, once it has one.
    pub picture: Option<String>,
}

impl Library {
    /// The recent projects, the last opened first.
    pub fn recent_projects(&self) -> Result<Vec<RecentRow>, Error> {
        let mut statement = self
            .conn
            .prepare(
                "SELECT key, folder, name, opened_at, picture_sha256 FROM recent_projects
                 ORDER BY id DESC",
            )
            .map_err(database(&self.path))?;
        let rows = statement
            .query_map([], |row| {
                Ok(RecentRow {
                    key: row.get(0)?,
                    folder: row.get(1)?,
                    name: row.get(2)?,
                    opened_at: row.get(3)?,
                    picture: row.get(4)?,
                })
            })
            .map_err(database(&self.path))?;
        rows.collect::<Result<_, _>>().map_err(database(&self.path))
    }

    /// Puts a project that was opened first in the list. A row it had keeps
    /// its picture: `row.picture` is not written here. Only the `keep`
    /// projects opened last stay.
    pub fn save_recent_project(&self, row: &RecentRow, keep: usize) -> Result<(), Error> {
        let transaction = self
            .conn
            .unchecked_transaction()
            .map_err(database(&self.path))?;
        // A folder that was another one before, such as on another drive
        // with the same letter, replaces that one.
        transaction
            .execute(
                "DELETE FROM recent_projects WHERE folder = ?1 AND key <> ?2",
                params![row.folder, row.key],
            )
            .map_err(database(&self.path))?;
        // The id goes up with each opening and gives the order: the clock
        // may be set back, and two openings can share a second.
        transaction
            .execute(
                "INSERT INTO recent_projects (id, key, folder, name, opened_at)
                 VALUES ((SELECT ifnull(max(id), 0) + 1 FROM recent_projects), ?1, ?2, ?3, ?4)
                 ON CONFLICT (key) DO UPDATE SET id = excluded.id, folder = excluded.folder,
                     name = excluded.name, opened_at = excluded.opened_at",
                params![row.key, row.folder, row.name, row.opened_at],
            )
            .map_err(database(&self.path))?;
        transaction
            .execute(
                "DELETE FROM recent_projects WHERE id NOT IN
                 (SELECT id FROM recent_projects ORDER BY id DESC LIMIT ?1)",
                params![i64::try_from(keep).unwrap_or(i64::MAX)],
            )
            .map_err(database(&self.path))?;
        transaction.commit().map_err(database(&self.path))
    }

    /// Takes a project off the list, with its picture. Its folder stays.
    pub fn remove_recent_project(&self, key: &str) -> Result<(), Error> {
        self.conn
            .execute("DELETE FROM recent_projects WHERE key = ?1", params![key])
            .map(|_| ())
            .map_err(database(&self.path))
    }

    /// Takes the project `from` off the list, now that it is in the folder
    /// of `to`, which gets its picture if it has none.
    pub fn move_recent_project(&self, from: &str, to: &str) -> Result<(), Error> {
        let transaction = self
            .conn
            .unchecked_transaction()
            .map_err(database(&self.path))?;
        transaction
            .execute(
                "UPDATE recent_projects SET (picture, picture_sha256) =
                     (SELECT picture, picture_sha256 FROM recent_projects WHERE key = ?1)
                 WHERE key = ?2 AND picture IS NULL",
                params![from, to],
            )
            .map_err(database(&self.path))?;
        transaction
            .execute("DELETE FROM recent_projects WHERE key = ?1", params![from])
            .map_err(database(&self.path))?;
        transaction.commit().map_err(database(&self.path))
    }

    /// Keeps `png` as the picture of a project on the list, and answers
    /// its SHA-256. The same picture again writes nothing, and neither does
    /// one of a project that is not on the list.
    pub fn save_recent_picture(&self, key: &str, png: &[u8]) -> Result<String, Error> {
        let sha256 = hex(Sha256::new_with_prefix(png));
        self.conn
            .execute(
                "UPDATE recent_projects SET picture = ?2, picture_sha256 = ?3
                 WHERE key = ?1 AND picture_sha256 IS NOT ?3",
                params![key, png, sha256],
            )
            .map_err(database(&self.path))?;
        Ok(sha256)
    }

    /// The picture of a project on the list, if it has one.
    pub fn recent_picture(&self, key: &str) -> Result<Option<Vec<u8>>, Error> {
        self.conn
            .query_row(
                "SELECT picture FROM recent_projects WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()
            .map(Option::flatten)
            .map_err(database(&self.path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(key: &str, folder: &str, at: &str) -> RecentRow {
        RecentRow {
            key: key.into(),
            folder: folder.into(),
            name: key.trim_start_matches('/').into(),
            opened_at: at.into(),
            picture: None,
        }
    }

    fn folders(library: &Library) -> Vec<String> {
        library
            .recent_projects()
            .unwrap()
            .into_iter()
            .map(|r| r.folder)
            .collect()
    }

    const NINE: &str = "2026-12-23T09:00:00Z";
    const TEN: &str = "2026-12-23T10:00:00Z";

    #[test]
    fn the_last_opened_comes_first_and_only_the_newest_stay() {
        let library = Library::in_memory().unwrap();
        for (key, at) in [("/a", NINE), ("/b", NINE), ("/c", TEN)] {
            library.save_recent_project(&row(key, key, at), 3).unwrap();
        }
        // Two of the same second keep the order they were opened in.
        assert_eq!(folders(&library), ["/c", "/b", "/a"]);
        library
            .save_recent_project(&row("/a", "/a", TEN), 3)
            .unwrap();
        assert_eq!(folders(&library), ["/a", "/c", "/b"]);
        library
            .save_recent_project(&row("/d", "/d", TEN), 3)
            .unwrap();
        assert_eq!(folders(&library), ["/d", "/a", "/c"]);
        library.remove_recent_project("/a").unwrap();
        library.remove_recent_project("/a").unwrap();
        assert_eq!(folders(&library), ["/d", "/c"]);
    }

    #[test]
    fn a_folder_reached_in_another_way_is_the_same_project() {
        let library = Library::in_memory().unwrap();
        library
            .save_recent_project(&row("/a", "/a", NINE), 9)
            .unwrap();
        library.save_recent_picture("/a", b"png").unwrap();
        library
            .save_recent_project(&row("/a", "/link", TEN), 9)
            .unwrap();
        assert_eq!(folders(&library), ["/link"]);
        assert_eq!(library.recent_picture("/a").unwrap().unwrap(), b"png");
        // The same folder name for another project takes the place of the
        // one before, whose picture is not its own.
        library
            .save_recent_project(&row("/b", "/link", TEN), 9)
            .unwrap();
        let rows = library.recent_projects().unwrap();
        assert_eq!(rows, [row("/b", "/link", TEN)]);
        assert_eq!(library.recent_picture("/b").unwrap(), None);
    }

    #[test]
    fn a_picture_belongs_to_its_project_and_moves_with_it() {
        let library = Library::in_memory().unwrap();
        library.save_recent_picture("/a", b"png").unwrap();
        assert_eq!(library.recent_picture("/a").unwrap(), None);
        library
            .save_recent_project(&row("/a", "/a", NINE), 9)
            .unwrap();
        let sha256 = library.save_recent_picture("/a", b"png").unwrap();
        let listed = library.recent_projects().unwrap();
        assert_eq!(listed[0].picture.as_ref(), Some(&sha256));

        library
            .save_recent_project(&row("/b", "/b", TEN), 9)
            .unwrap();
        library.move_recent_project("/a", "/b").unwrap();
        let listed = library.recent_projects().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].picture.as_ref(), Some(&sha256));
        assert_eq!(library.recent_picture("/b").unwrap().unwrap(), b"png");

        // A project that has a picture of its own keeps it.
        library
            .save_recent_project(&row("/c", "/c", TEN), 9)
            .unwrap();
        library.save_recent_picture("/c", b"new").unwrap();
        library.move_recent_project("/b", "/c").unwrap();
        assert_eq!(library.recent_picture("/c").unwrap().unwrap(), b"new");
    }
}
