//! How good each model was at the tasks of the evaluation suite (F-312): one
//! row for each run. What a run's `result` holds is `acw-app`'s business;
//! this table keeps it as it is, by the model it is of.

use rusqlite::params;

use super::{Library, database};
use crate::error::Error;

/// One run of the tasks on one model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BenchmarkRow {
    /// When the run started, as RFC 3339 in UTC.
    pub started: String,
    /// The adapter's name, such as `anthropic`.
    pub provider: String,
    /// The model's id, as the settings name it.
    pub model: String,
    /// What it gave, as JSON.
    pub result: String,
}

impl Library {
    /// Adds a run and gives its number.
    pub fn add_benchmark_run(&self, row: &BenchmarkRow) -> Result<i64, Error> {
        self.conn
            .execute(
                "INSERT INTO benchmark_runs (started, provider, model, result)
                 VALUES (?1, ?2, ?3, ?4)",
                params![row.started, row.provider, row.model, row.result],
            )
            .map_err(database(&self.path))?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Writes what the run `id` gave by now. Answers whether it is still
    /// there.
    pub fn set_benchmark_result(&self, id: i64, result: &str) -> Result<bool, Error> {
        self.conn
            .execute(
                "UPDATE benchmark_runs SET result = ?2 WHERE id = ?1",
                params![id, result],
            )
            .map(|changed| changed > 0)
            .map_err(database(&self.path))
    }

    /// Every run with its number, the newest first.
    pub fn benchmark_runs(&self) -> Result<Vec<(i64, BenchmarkRow)>, Error> {
        let mut statement = self
            .conn
            .prepare(
                "SELECT id, started, provider, model, result
                 FROM benchmark_runs
                 ORDER BY started DESC, id DESC",
            )
            .map_err(database(&self.path))?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get(0)?,
                    BenchmarkRow {
                        started: row.get(1)?,
                        provider: row.get(2)?,
                        model: row.get(3)?,
                        result: row.get(4)?,
                    },
                ))
            })
            .map_err(database(&self.path))?;
        rows.collect::<Result<_, _>>().map_err(database(&self.path))
    }

    /// Removes the run `id`. Answers whether it was there.
    pub fn remove_benchmark_run(&self, id: i64) -> Result<bool, Error> {
        self.conn
            .execute("DELETE FROM benchmark_runs WHERE id = ?1", params![id])
            .map(|removed| removed > 0)
            .map_err(database(&self.path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(started: &str, model: &str) -> BenchmarkRow {
        BenchmarkRow {
            started: started.into(),
            provider: "anthropic".into(),
            model: model.into(),
            result: "{}".into(),
        }
    }

    #[test]
    fn a_run_is_added_written_again_and_removed() {
        let library = Library::in_memory().unwrap();
        let old = row("2026-12-01T10:00:00Z", "old");
        let new = row("2026-12-02T10:00:00Z", "new");
        let new_id = library.add_benchmark_run(&new).unwrap();
        let old_id = library.add_benchmark_run(&old).unwrap();
        assert!(library.set_benchmark_result(old_id, "[1]").unwrap());
        let written = BenchmarkRow {
            result: "[1]".into(),
            ..old
        };
        assert_eq!(
            library.benchmark_runs().unwrap(),
            [(new_id, new.clone()), (old_id, written)]
        );
        assert!(library.remove_benchmark_run(old_id).unwrap());
        assert!(!library.remove_benchmark_run(old_id).unwrap());
        assert!(!library.set_benchmark_result(old_id, "[]").unwrap());
        assert_eq!(library.benchmark_runs().unwrap(), [(new_id, new)]);
    }
}
