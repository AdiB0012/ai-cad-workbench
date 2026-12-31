//! The library database (docs/architecture.md, "Data and storage"): one
//! SQLite file in the user's app-data folder, apart from any project.
//!
//! The library is only the catalogue. A project pins the values it builds
//! with in `targets.lock` (AD-13), so it never reads the library to
//! rebuild. This crate keeps the rows; what a row means, such as whether a
//! material's values are allowed, is checked in `acw-rules`.
//!
//! The file's schema version is SQLite's `user_version`. Opening the file
//! runs every migration in [`MIGRATIONS`] that it has not had yet, in
//! order and in one transaction, so a failed migration leaves the file as
//! it was. A file from a newer app is refused, never written (NF-22).
//!
//! No secret goes into the library (F-306, F-811).

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use crate::error::Error;

pub mod benchmarks;
pub mod chats;
pub mod decisions;
pub mod ledger;
pub mod recent;

/// The library's file name in the app-data folder.
pub const FILE_NAME: &str = "library.sqlite3";

/// The schema steps, oldest first: step `n` takes the file from version
/// `n` to `n + 1`. A new table or column is a new step at the end; a step
/// that shipped never changes.
pub const MIGRATIONS: &[&str] = &[
    // Version 1 (ACW-55, F-502): the materials the user edited or added.
    // A row whose id is a built-in material's holds the user's edit of
    // it; any other row is a material the user added. `toml` is the
    // material as a built-in material's file holds it.
    "CREATE TABLE materials (
        id TEXT PRIMARY KEY NOT NULL,
        toml TEXT NOT NULL
    ) STRICT;",
    // Version 2 (ACW-54, F-501): the fit tables the user calibrated, one
    // per printer and material. `toml` is the table as `acw-rules` writes
    // it; a pair without a row uses its default table.
    "CREATE TABLE fit_calibrations (
        printer TEXT NOT NULL,
        material TEXT NOT NULL,
        toml TEXT NOT NULL,
        PRIMARY KEY (printer, material)
    ) STRICT;",
    // Version 3 (ACW-46, F-305): the cost ledger, one row for each reply a
    // provider reported usage for. `at` is RFC 3339 in UTC, `provider` the
    // adapter's name and `project` the project's folder. `cost_usd` is NULL
    // when the model's price was unknown.
    "CREATE TABLE ledger (
        id INTEGER PRIMARY KEY NOT NULL,
        at TEXT NOT NULL,
        provider TEXT NOT NULL,
        model TEXT NOT NULL,
        project TEXT NOT NULL,
        input_tokens INTEGER NOT NULL,
        output_tokens INTEGER NOT NULL,
        cost_usd REAL
    ) STRICT;
    CREATE INDEX ledger_at ON ledger (at);
    CREATE INDEX ledger_project ON ledger (project);",
    // Version 4 (ACW-53, F-500): the printers imported from a slicer.
    // `toml` is the profile as a built-in printer's file holds it.
    "CREATE TABLE printer_profiles (
        id TEXT PRIMARY KEY NOT NULL,
        toml TEXT NOT NULL
    ) STRICT;",
    // Version 5 (ACW-90, NF-12): the conversation files this app wrote,
    // each as the SHA-256 of its bytes. A file that is not here came from
    // somewhere else, so its text counts as outside text.
    "CREATE TABLE chat_files (
        sha256 TEXT PRIMARY KEY NOT NULL
    ) STRICT;",
    // Version 6 (ACW-96): the projects opened last. `key` is the folder's
    // real path, `folder` the path as the user opened it, `opened_at` RFC
    // 3339 in UTC. `picture` is a small PNG of the model. A higher `id` was
    // opened later.
    "CREATE TABLE recent_projects (
        id INTEGER PRIMARY KEY NOT NULL,
        key TEXT UNIQUE NOT NULL,
        folder TEXT NOT NULL,
        name TEXT NOT NULL,
        opened_at TEXT NOT NULL,
        picture BLOB,
        picture_sha256 TEXT
    ) STRICT;",
    // Version 7 (ACW-106, F-400): the components the user edited or added.
    // A row whose id is a built-in component's holds the user's edit of
    // it; any other row is a component the user added. `toml` is the spec
    // as a built-in component's file holds it.
    "CREATE TABLE components (
        id TEXT PRIMARY KEY NOT NULL,
        toml TEXT NOT NULL
    ) STRICT;",
    // Version 8 (ACW-132, F-212, NF-12): the decisions this user made, in
    // any project, each as the SHA-256 of its text, its reason and its
    // time. One that is not here came with a project from somewhere else.
    "CREATE TABLE own_decisions (
        sha256 TEXT PRIMARY KEY NOT NULL
    ) STRICT;",
    // Version 9 (ACW-142, F-312): how good each model was at the tasks of
    // the evaluation suite, one row for each run. `started` is RFC 3339 in
    // UTC, `provider` the adapter's name and `result` what the run gave, as
    // JSON that `acw-app` writes.
    "CREATE TABLE benchmark_runs (
        id INTEGER PRIMARY KEY NOT NULL,
        started TEXT NOT NULL,
        provider TEXT NOT NULL,
        model TEXT NOT NULL,
        result TEXT NOT NULL
    ) STRICT;",
];

/// How long a call waits while another app instance writes the file. A
/// write holds the core's command queue, so the wait is short; after it,
/// the call fails with the reason and changes nothing (NF-05).
const BUSY_TIMEOUT: Duration = Duration::from_millis(500);

/// One row of the materials table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterialRow {
    pub id: String,
    /// The material's TOML text, as a built-in material's file holds it.
    pub toml: String,
}

/// One row of the components table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentRow {
    pub id: String,
    /// The spec's TOML text, as a built-in component's file holds it.
    pub toml: String,
}

/// One row of the fit calibrations table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalibrationRow {
    /// The printer profile's id.
    pub printer: String,
    /// The material's id.
    pub material: String,
    /// The calibrated fit table's TOML text.
    pub toml: String,
}

/// One row of the printer profiles table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrinterRow {
    pub id: String,
    /// The profile's TOML text, as a built-in printer's file holds it.
    pub toml: String,
}

/// An open library database.
#[derive(Debug)]
pub struct Library {
    path: PathBuf,
    conn: Connection,
}

impl Library {
    /// Opens the library at `path`, making the file and its folder if they
    /// do not exist, and brings its schema up to date.
    pub fn open(path: &Path) -> Result<Self, Error> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(crate::error::io(folder))?;
        }
        let conn = Connection::open(path).map_err(database(path))?;
        Self::ready(path.to_path_buf(), conn)
    }

    /// A library that lives in memory and is gone when dropped, for tests.
    pub fn in_memory() -> Result<Self, Error> {
        let path = PathBuf::from(":memory:");
        let conn = Connection::open_in_memory().map_err(database(&path))?;
        Self::ready(path, conn)
    }

    fn ready(path: PathBuf, mut conn: Connection) -> Result<Self, Error> {
        conn.busy_timeout(BUSY_TIMEOUT).map_err(database(&path))?;
        migrate(&path, &mut conn)?;
        Ok(Self { path, conn })
    }

    /// The file the library lives in.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Every material row, by id.
    pub fn materials(&self) -> Result<Vec<MaterialRow>, Error> {
        let mut statement = self
            .conn
            .prepare("SELECT id, toml FROM materials ORDER BY id")
            .map_err(database(&self.path))?;
        let rows = statement
            .query_map([], |row| {
                Ok(MaterialRow {
                    id: row.get(0)?,
                    toml: row.get(1)?,
                })
            })
            .map_err(database(&self.path))?;
        rows.collect::<Result<_, _>>().map_err(database(&self.path))
    }

    /// The material row with this id, if the library has one.
    pub fn material(&self, id: &str) -> Result<Option<MaterialRow>, Error> {
        self.conn
            .query_row(
                "SELECT id, toml FROM materials WHERE id = ?1",
                params![id],
                |row| {
                    Ok(MaterialRow {
                        id: row.get(0)?,
                        toml: row.get(1)?,
                    })
                },
            )
            .optional()
            .map_err(database(&self.path))
    }

    /// Saves a material row, in place of any row with its id.
    pub fn save_material(&self, row: &MaterialRow) -> Result<(), Error> {
        self.conn
            .execute(
                "INSERT INTO materials (id, toml) VALUES (?1, ?2)
                 ON CONFLICT (id) DO UPDATE SET toml = excluded.toml",
                params![row.id, row.toml],
            )
            .map(|_| ())
            .map_err(database(&self.path))
    }

    /// Removes the material row with this id. Answers whether there was
    /// one.
    pub fn remove_material(&self, id: &str) -> Result<bool, Error> {
        self.conn
            .execute("DELETE FROM materials WHERE id = ?1", params![id])
            .map(|removed| removed > 0)
            .map_err(database(&self.path))
    }
}

impl Library {
    /// Every fit calibration row, by printer, then material.
    pub fn calibrations(&self) -> Result<Vec<CalibrationRow>, Error> {
        let mut statement = self
            .conn
            .prepare(
                "SELECT printer, material, toml FROM fit_calibrations ORDER BY printer, material",
            )
            .map_err(database(&self.path))?;
        let rows = statement
            .query_map([], |row| {
                Ok(CalibrationRow {
                    printer: row.get(0)?,
                    material: row.get(1)?,
                    toml: row.get(2)?,
                })
            })
            .map_err(database(&self.path))?;
        rows.collect::<Result<_, _>>().map_err(database(&self.path))
    }

    /// Saves a fit calibration row, in place of any row for its printer
    /// and material.
    pub fn save_calibration(&self, row: &CalibrationRow) -> Result<(), Error> {
        self.conn
            .execute(
                "INSERT INTO fit_calibrations (printer, material, toml) VALUES (?1, ?2, ?3)
                 ON CONFLICT (printer, material) DO UPDATE SET toml = excluded.toml",
                params![row.printer, row.material, row.toml],
            )
            .map(|_| ())
            .map_err(database(&self.path))
    }

    /// Removes the fit calibration row of a printer and a material. One
    /// that is not there changes nothing.
    pub fn remove_calibration(&self, printer: &str, material: &str) -> Result<(), Error> {
        self.conn
            .execute(
                "DELETE FROM fit_calibrations WHERE printer = ?1 AND material = ?2",
                params![printer, material],
            )
            .map(|_| ())
            .map_err(database(&self.path))
    }
}

impl Library {
    /// Every imported printer's row, by id.
    pub fn printers(&self) -> Result<Vec<PrinterRow>, Error> {
        let mut statement = self
            .conn
            .prepare("SELECT id, toml FROM printer_profiles ORDER BY id")
            .map_err(database(&self.path))?;
        let rows = statement
            .query_map([], |row| {
                Ok(PrinterRow {
                    id: row.get(0)?,
                    toml: row.get(1)?,
                })
            })
            .map_err(database(&self.path))?;
        rows.collect::<Result<_, _>>().map_err(database(&self.path))
    }

    /// The components the user edited or added, by id (F-400).
    pub fn components(&self) -> Result<Vec<ComponentRow>, Error> {
        let mut statement = self
            .conn
            .prepare("SELECT id, toml FROM components ORDER BY id")
            .map_err(database(&self.path))?;
        let rows = statement
            .query_map([], |row| {
                Ok(ComponentRow {
                    id: row.get(0)?,
                    toml: row.get(1)?,
                })
            })
            .map_err(database(&self.path))?;
        rows.collect::<Result<_, _>>().map_err(database(&self.path))
    }

    /// Saves a component's row, in place of any row with its id.
    pub fn save_component(&self, row: &ComponentRow) -> Result<(), Error> {
        self.conn
            .execute(
                "INSERT INTO components (id, toml) VALUES (?1, ?2)
                 ON CONFLICT (id) DO UPDATE SET toml = excluded.toml",
                params![row.id, row.toml],
            )
            .map(|_| ())
            .map_err(database(&self.path))
    }

    /// Removes the component's row with this id. Answers whether there was
    /// one.
    pub fn remove_component(&self, id: &str) -> Result<bool, Error> {
        self.conn
            .execute("DELETE FROM components WHERE id = ?1", params![id])
            .map(|removed| removed > 0)
            .map_err(database(&self.path))
    }

    /// Saves an imported printer's row, in place of any row with its id.
    pub fn save_printer(&self, row: &PrinterRow) -> Result<(), Error> {
        self.conn
            .execute(
                "INSERT INTO printer_profiles (id, toml) VALUES (?1, ?2)
                 ON CONFLICT (id) DO UPDATE SET toml = excluded.toml",
                params![row.id, row.toml],
            )
            .map(|_| ())
            .map_err(database(&self.path))
    }

    /// Removes the imported printer with this id together with its
    /// calibrated fit tables: both or neither. Answers whether there was
    /// such a printer; without one, nothing is removed.
    pub fn remove_printer(&self, id: &str) -> Result<bool, Error> {
        // "Unchecked" only means that the compiler does not rule out a
        // second transaction inside this one; there is none.
        let transaction = self
            .conn
            .unchecked_transaction()
            .map_err(database(&self.path))?;
        let removed = transaction
            .execute("DELETE FROM printer_profiles WHERE id = ?1", params![id])
            .map_err(database(&self.path))?;
        if removed == 0 {
            return Ok(false);
        }
        transaction
            .execute(
                "DELETE FROM fit_calibrations WHERE printer = ?1",
                params![id],
            )
            .map_err(database(&self.path))?;
        transaction.commit().map_err(database(&self.path))?;
        Ok(true)
    }
}

/// The schema version of the file: SQLite's `user_version`.
fn version(path: &Path, conn: &Connection) -> Result<u32, Error> {
    let found: i64 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(database(path))?;
    u32::try_from(found).map_err(|_| Error::Invalid {
        path: path.to_path_buf(),
        message: format!("the schema version {found} is out of range"),
    })
}

/// Runs the steps of [`MIGRATIONS`] the file has not had, in one
/// transaction that also takes the write lock, so two app instances that
/// open an old file at once cannot both migrate it.
fn migrate(path: &Path, conn: &mut Connection) -> Result<(), Error> {
    let supported = schema_version();
    let found = version(path, conn)?;
    if found > supported {
        return Err(Error::UnsupportedVersion {
            path: path.to_path_buf(),
            found,
            supported,
        });
    }
    if found == supported {
        return Ok(());
    }
    let transaction = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database(path))?;
    // Another instance may have migrated the file while this one waited.
    let found = version(path, &transaction)?;
    if found > supported {
        return Err(Error::UnsupportedVersion {
            path: path.to_path_buf(),
            found,
            supported,
        });
    }
    for step in MIGRATIONS.iter().skip(found as usize) {
        transaction.execute_batch(step).map_err(database(path))?;
    }
    transaction
        .pragma_update(None, "user_version", supported)
        .map_err(database(path))?;
    transaction.commit().map_err(database(path))
}

/// The schema version this app writes: the number of steps.
pub fn schema_version() -> u32 {
    // The list is a constant of a few entries; it cannot reach u32::MAX.
    u32::try_from(MIGRATIONS.len()).unwrap_or(u32::MAX)
}

/// Attach the library's path to an SQLite error.
fn database(path: &Path) -> impl Fn(rusqlite::Error) -> Error + '_ {
    move |err| Error::Database {
        path: path.to_path_buf(),
        message: err.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, toml: &str) -> MaterialRow {
        MaterialRow {
            id: id.into(),
            toml: toml.into(),
        }
    }

    #[test]
    fn a_new_library_has_the_current_schema_and_no_rows() {
        let library = Library::in_memory().unwrap();
        assert_eq!(version(library.path(), &library.conn).unwrap(), 9);
        assert_eq!(schema_version(), 9);
        assert!(library.ledger_month("2026-12").unwrap().is_empty());
        assert!(library.materials().unwrap().is_empty());
        assert!(library.calibrations().unwrap().is_empty());
        assert!(library.printers().unwrap().is_empty());
        assert!(library.components().unwrap().is_empty());
        assert!(library.recent_projects().unwrap().is_empty());
        assert!(library.benchmark_runs().unwrap().is_empty());
    }

    fn calibration(printer: &str, material: &str, toml: &str) -> CalibrationRow {
        CalibrationRow {
            printer: printer.into(),
            material: material.into(),
            toml: toml.into(),
        }
    }

    #[test]
    fn a_calibration_is_saved_per_printer_and_material_and_replaced() {
        let library = Library::in_memory().unwrap();
        for (printer, material, toml) in [
            ("bambu-lab-p1s", "pla", "a"),
            ("bambu-lab-p1p", "pla", "b"),
            ("bambu-lab-p1s", "petg", "c"),
            ("bambu-lab-p1s", "pla", "d"),
        ] {
            library
                .save_calibration(&calibration(printer, material, toml))
                .unwrap();
        }
        assert_eq!(
            library.calibrations().unwrap(),
            vec![
                calibration("bambu-lab-p1p", "pla", "b"),
                calibration("bambu-lab-p1s", "petg", "c"),
                calibration("bambu-lab-p1s", "pla", "d"),
            ]
        );
        // Materials and calibrations are kept apart.
        assert!(library.materials().unwrap().is_empty());

        // One row goes at a time; one that is not there changes nothing.
        for (printer, material) in [("bambu-lab-p1s", "pla"), ("bambu-lab-p1s", "asa")] {
            library.remove_calibration(printer, material).unwrap();
        }
        assert_eq!(
            library.calibrations().unwrap(),
            vec![
                calibration("bambu-lab-p1p", "pla", "b"),
                calibration("bambu-lab-p1s", "petg", "c"),
            ]
        );
    }

    fn printer(id: &str, toml: &str) -> PrinterRow {
        PrinterRow {
            id: id.into(),
            toml: toml.into(),
        }
    }

    #[test]
    fn components_are_kept_by_id_and_removed() {
        let library = Library::in_memory().unwrap();
        let row = |id: &str, toml: &str| ComponentRow {
            id: id.into(),
            toml: toml.into(),
        };
        library.save_component(&row("user-b", "1")).unwrap();
        library.save_component(&row("user-a", "2")).unwrap();
        library.save_component(&row("user-b", "3")).unwrap();
        assert_eq!(
            library.components().unwrap(),
            [row("user-a", "2"), row("user-b", "3")]
        );
        assert!(library.remove_component("user-b").unwrap());
        assert!(!library.remove_component("user-b").unwrap());
        assert_eq!(library.components().unwrap(), [row("user-a", "2")]);
    }

    #[test]
    fn a_removed_printer_takes_its_calibrations_along() {
        let library = Library::in_memory().unwrap();
        library.save_printer(&printer("user-b", "1")).unwrap();
        library.save_printer(&printer("user-a", "2")).unwrap();
        library.save_printer(&printer("user-b", "3")).unwrap();
        assert_eq!(
            library.printers().unwrap(),
            vec![printer("user-a", "2"), printer("user-b", "3")]
        );
        for p in ["user-a", "user-b", "bambu-lab-p1s"] {
            for m in ["pla", "petg"] {
                library.save_calibration(&calibration(p, m, "x")).unwrap();
            }
        }
        assert!(library.remove_printer("user-b").unwrap());
        assert_eq!(library.printers().unwrap(), vec![printer("user-a", "2")]);
        let left: Vec<String> = library
            .calibrations()
            .unwrap()
            .into_iter()
            .map(|c| c.printer)
            .collect();
        assert_eq!(left, ["bambu-lab-p1s", "bambu-lab-p1s", "user-a", "user-a"]);
        // One that is not there, such as a built-in printer, leaves all.
        for id in ["user-b", "bambu-lab-p1s"] {
            assert!(!library.remove_printer(id).unwrap());
        }
        assert_eq!(library.calibrations().unwrap().len(), 4);
        library.save_printer(&printer("user-b", "4")).unwrap();
        assert_eq!(library.printers().unwrap().len(), 2);
    }

    #[test]
    fn rows_are_saved_replaced_and_removed() {
        let library = Library::in_memory().unwrap();
        library.save_material(&row("pla", "name = 1")).unwrap();
        library.save_material(&row("my-pla", "name = 2")).unwrap();
        assert_eq!(
            library.materials().unwrap(),
            vec![row("my-pla", "name = 2"), row("pla", "name = 1")]
        );
        library.save_material(&row("pla", "name = 3")).unwrap();
        assert_eq!(
            library.material("pla").unwrap(),
            Some(row("pla", "name = 3"))
        );
        assert!(library.remove_material("pla").unwrap());
        assert!(!library.remove_material("pla").unwrap());
        assert_eq!(library.material("pla").unwrap(), None);
        assert_eq!(
            library.materials().unwrap(),
            vec![row("my-pla", "name = 2")]
        );
    }

    #[test]
    fn the_file_keeps_its_rows_and_is_made_with_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app data").join(FILE_NAME);
        Library::open(&path)
            .unwrap()
            .save_material(&row("pla", "x"))
            .unwrap();
        let again = Library::open(&path).unwrap();
        assert_eq!(again.path(), path);
        assert_eq!(again.materials().unwrap(), vec![row("pla", "x")]);
    }

    #[test]
    fn a_file_from_a_newer_app_is_refused_and_left_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch("CREATE TABLE later (x TEXT); PRAGMA user_version = 10;")
                .unwrap();
        }
        let err = Library::open(&path).unwrap_err();
        assert!(
            matches!(
                err,
                Error::UnsupportedVersion {
                    found: 10,
                    supported,
                    ..
                } if supported == schema_version()
            ),
            "{err}"
        );
        let conn = Connection::open(&path).unwrap();
        let tables: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name = 'materials'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tables, 0);
    }

    #[test]
    fn a_file_that_is_no_database_is_refused_and_left_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        std::fs::write(&path, "not a database, but long enough to have a header").unwrap();
        let err = Library::open(&path).unwrap_err();
        assert!(matches!(err, Error::Database { .. }), "{err}");
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "not a database, but long enough to have a header"
        );
    }

    #[test]
    fn an_older_file_gets_only_the_steps_it_lacks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(MIGRATIONS[0]).unwrap();
            conn.execute_batch("PRAGMA user_version = 1;").unwrap();
            conn.execute(
                "INSERT INTO materials (id, toml) VALUES ('pla', 'kept')",
                [],
            )
            .unwrap();
        }
        let library = Library::open(&path).unwrap();
        assert_eq!(library.materials().unwrap(), vec![row("pla", "kept")]);
        assert_eq!(
            version(library.path(), &library.conn).unwrap(),
            schema_version()
        );
        library.save_printer(&printer("user-a", "p")).unwrap();
        library
            .save_calibration(&calibration("bambu-lab-p1s", "pla", "new"))
            .unwrap();
        drop(library);
        let library = Library::open(&path).unwrap();
        assert_eq!(library.materials().unwrap(), vec![row("pla", "kept")]);
        assert_eq!(
            library.calibrations().unwrap(),
            vec![calibration("bambu-lab-p1s", "pla", "new")]
        );
        assert_eq!(library.printers().unwrap(), vec![printer("user-a", "p")]);
    }

    #[test]
    fn a_conversation_file_is_known_by_its_digest() {
        let library = Library::in_memory().unwrap();
        assert!(!library.has_chat_file("ab12").unwrap());
        library.add_chat_file("ab12").unwrap();
        library.add_chat_file("ab12").unwrap();
        assert!(library.has_chat_file("ab12").unwrap());
        library.remove_chat_file("ab12").unwrap();
        assert!(!library.has_chat_file("ab12").unwrap());
    }

    #[test]
    fn a_write_waits_briefly_for_another_writer_then_fails() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let library = Library::open(&path).unwrap();
        let other = Connection::open(&path).unwrap();
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        let started = std::time::Instant::now();
        let err = library.save_material(&row("pla", "x")).unwrap_err();
        assert!(matches!(err, Error::Database { .. }), "{err}");
        assert!(err.to_string().contains("locked"), "{err}");
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
        other.execute_batch("ROLLBACK").unwrap();
        library.save_material(&row("pla", "x")).unwrap();
        assert_eq!(library.materials().unwrap(), vec![row("pla", "x")]);
    }

    #[test]
    fn a_table_is_strict() {
        let library = Library::in_memory().unwrap();
        let err = library
            .conn
            .execute("INSERT INTO materials (id, toml) VALUES ('pla', x'00')", [])
            .unwrap_err();
        assert!(err.to_string().contains("cannot store BLOB"), "{err}");
        let err = library
            .conn
            .execute(
                "INSERT INTO fit_calibrations (printer, material, toml) VALUES ('p', 'm', x'00')",
                [],
            )
            .unwrap_err();
        assert!(err.to_string().contains("cannot store BLOB"), "{err}");
    }
}
