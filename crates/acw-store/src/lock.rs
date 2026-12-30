//! A file with the operating system's lock on it: an open project's
//! (`session.rs`) and the mark of a running app (`logs.rs`).

use std::fs::{File, TryLockError};
use std::io;
use std::ops::{Deref, DerefMut};

/// A file that this app holds locked as long as the value lives. The system
/// releases the lock with the process.
///
/// It is let go by name, not by closing the file alone: a program that
/// another thread is starting at that moment has a copy of every open file
/// until it runs, and the lock would last as long as the copy. A project
/// closed and opened again would be "open in another window".
#[derive(Debug)]
pub(crate) struct Locked(File);

impl Locked {
    /// Locks `file`, once whoever holds it has let go.
    pub(crate) fn wait(file: File) -> io::Result<Self> {
        file.lock()?;
        Ok(Self(file))
    }

    /// Locks `file`, unless another holds it.
    pub(crate) fn unless_held(file: File) -> Result<Self, TryLockError> {
        file.try_lock()?;
        Ok(Self(file))
    }
}

impl Deref for Locked {
    type Target = File;

    fn deref(&self) -> &File {
        &self.0
    }
}

impl DerefMut for Locked {
    fn deref_mut(&mut self) -> &mut File {
        &mut self.0
    }
}

impl Drop for Locked {
    fn drop(&mut self) {
        // When this fails, closing the file is what is left.
        let _ = self.0.unlock();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The copy here stays open longer than that of any program that is
    /// being started.
    #[test]
    fn a_lock_ends_with_its_owner_though_a_copy_of_the_file_is_open() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lock");
        File::create(&path).unwrap();
        let open = || File::options().write(true).open(&path);
        let held = Locked::unless_held(open().unwrap()).unwrap();
        let copy = held.try_clone().unwrap();
        let refused = Locked::unless_held(open().unwrap());
        assert!(matches!(refused, Err(TryLockError::WouldBlock)));
        drop(held);
        drop(Locked::unless_held(open().unwrap()).unwrap());
        drop(copy);
    }
}
