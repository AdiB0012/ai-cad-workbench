//! Which decisions this user made (F-212, NF-12). A project folder can come
//! from someone else, with a `decisions.json` that says "always" this or
//! that. The library knows the user's own by their digest
//! (`acw_core::decisions::digest`), so any other one waits until they say
//! that they decided it too.

use rusqlite::params;

use super::{Library, database};
use crate::error::Error;

impl Library {
    /// Remembers decisions of this user, by their digests: all or none.
    pub fn add_own_decisions(&self, digests: &[String]) -> Result<(), Error> {
        let write = || {
            let batch = self.conn.unchecked_transaction()?;
            for digest in digests {
                batch.execute(
                    "INSERT OR IGNORE INTO own_decisions (sha256) VALUES (?1)",
                    params![digest],
                )?;
            }
            batch.commit()
        };
        write().map_err(database(&self.path))
    }

    /// Whether this user made the decision with this digest.
    pub fn has_own_decision(&self, digest: &str) -> Result<bool, Error> {
        self.conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM own_decisions WHERE sha256 = ?1)",
                params![digest],
                |row| row.get(0),
            )
            .map_err(database(&self.path))
    }
}
