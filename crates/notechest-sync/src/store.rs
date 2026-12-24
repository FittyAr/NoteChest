//! Where devices leave their objects for each other.

use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use uuid::Uuid;

/// A place that keeps opaque files. It does not need to be trusted, nor to offer locks or
/// ordering: a file may take time to show up elsewhere, and deleted ones may come back.
///
/// Paths have one folder at most (`vault.json`, `changes/…`).
pub trait Store: Send + Sync {
    /// File names in a folder. A missing folder is empty.
    fn list(&self, folder: &str) -> io::Result<Vec<String>>;
    /// The content of a file, or `None` if it is not there.
    fn get(&self, path: &str) -> io::Result<Option<Vec<u8>>>;
    /// Write a file. Nobody should see it half-written; the engine tries again later with one
    /// it cannot open.
    fn put(&self, path: &str, data: &[u8]) -> io::Result<()>;
    /// Delete a file; fine if it is not there.
    fn delete(&self, path: &str) -> io::Result<()>;
}

/// Whether a path is one of those the engine uses. Stores refuse any other, so that none can
/// lead outside of them.
pub fn is_object_path(path: &str) -> bool {
    path.split('/').all(|part| {
        !part.is_empty()
            && !part.starts_with('.')
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.'))
    })
}

/// A folder: local, on a network drive or USB stick, or kept in step by another tool such as
/// Syncthing.
#[derive(Clone, Debug)]
pub struct FolderStore {
    root: PathBuf,
}

impl FolderStore {
    /// Use a folder, which must exist: creating it would hide that a drive is not mounted.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// The folder.
    pub fn root(&self) -> &Path {
        &self.root
    }

    fn path(&self, path: &str) -> io::Result<PathBuf> {
        if !is_object_path(path) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "object name"));
        }
        if !self.root.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "the sync folder is not available",
            ));
        }
        Ok(self.root.join(path))
    }
}

impl Store for FolderStore {
    fn list(&self, folder: &str) -> io::Result<Vec<String>> {
        let entries = match fs::read_dir(self.path(folder)?) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let mut names = Vec::new();
        for entry in entries {
            let entry = entry?;
            if entry.file_type()?.is_file()
                && let Ok(name) = entry.file_name().into_string()
                && !name.starts_with('.')
            {
                names.push(name);
            }
        }
        names.sort_unstable();
        Ok(names)
    }

    fn get(&self, path: &str) -> io::Result<Option<Vec<u8>>> {
        match fs::read(self.path(path)?) {
            Ok(data) => Ok(Some(data)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn put(&self, path: &str, data: &[u8]) -> io::Result<()> {
        let path = self.path(path)?;
        let folder = path.parent().unwrap_or(&self.root);
        fs::create_dir_all(folder)?;
        let temp = folder.join(format!(".{}.tmp", Uuid::now_v7().simple()));
        let written = fs::File::create_new(&temp)
            .and_then(|mut file| {
                file.write_all(data)?;
                file.sync_all()
            })
            .and_then(|()| fs::rename(&temp, &path));
        if written.is_err() {
            // Best effort: the error that matters is the first one.
            let _ = fs::remove_file(&temp);
        }
        written
    }

    fn delete(&self, path: &str) -> io::Result<()> {
        match fs::remove_file(self.path(path)?) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_keeps_files_and_ignores_leftovers() {
        let dir = tempfile::tempdir().unwrap();
        let store = FolderStore::new(dir.path());
        assert!(store.list("changes").unwrap().is_empty());
        assert_eq!(store.get("changes/a").unwrap(), None);
        store.put("changes/a", b"1").unwrap();
        store.put("changes/a", b"2").unwrap();
        fs::write(dir.path().join("changes/.half.tmp"), b"x").unwrap();
        assert_eq!(store.list("changes").unwrap(), ["a"]);
        assert_eq!(store.get("changes/a").unwrap().unwrap(), b"2");
        store.delete("changes/a").unwrap();
        store.delete("changes/a").unwrap();
        assert!(store.list("changes").unwrap().is_empty());
    }

    #[test]
    fn a_missing_folder_is_an_error_and_names_cannot_leave_it() {
        let dir = tempfile::tempdir().unwrap();
        let gone = FolderStore::new(dir.path().join("usb"));
        assert!(gone.list("changes").is_err() && gone.put("a", b"").is_err());
        assert!(!gone.root().exists());
        let store = FolderStore::new(dir.path());
        for bad in ["../a", "a/../b", "/etc/a", "a\\b", "", "a//b"] {
            assert!(store.put(bad, b"").is_err(), "{bad}");
        }
    }
}
