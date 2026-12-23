//! Which conversation files this app wrote (NF-12). A project folder can
//! come from someone else, with conversations in it. Their text, and the
//! marks they carry on outside text, are only as good as whoever wrote
//! them. The library knows the files of this app by their digest, so any
//! other file counts as outside text.

use rusqlite::params;

use super::{Library, database};
use crate::error::Error;

impl Library {
    /// Remembers a conversation file by the SHA-256 of its bytes.
    pub fn add_chat_file(&self, sha256: &str) -> Result<(), Error> {
        self.conn
            .execute(
                "INSERT OR IGNORE INTO chat_files (sha256) VALUES (?1)",
                params![sha256],
            )
            .map(|_| ())
            .map_err(database(&self.path))
    }

    /// Forgets the state a conversation file no longer has.
    pub fn remove_chat_file(&self, sha256: &str) -> Result<(), Error> {
        self.conn
            .execute("DELETE FROM chat_files WHERE sha256 = ?1", params![sha256])
            .map(|_| ())
            .map_err(database(&self.path))
    }

    /// Whether this app wrote the conversation file with this SHA-256.
    pub fn has_chat_file(&self, sha256: &str) -> Result<bool, Error> {
        self.conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM chat_files WHERE sha256 = ?1)",
                params![sha256],
                |row| row.get(0),
            )
            .map_err(database(&self.path))
    }
}
