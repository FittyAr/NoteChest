//! Starting an installation from a collection that already exists (first-run wizard):
//! the user points at their `notechest.db` (or the `cardfile.db` of a version from
//! before the rename) or its data folder, from another computer, another operating
//! system's drive or an earlier installation.
//!
//! The file is validated like a restore source before anything changes. It is then
//! either copied into this computer's data folder (the safe default, the same
//! validated `VACUUM INTO` copy a restore makes) or used where it is, through the
//! same pointer file as a data folder moved from Settings.

use std::path::{Path, PathBuf};

use notechest_core::AppSettings;
use notechest_db::{CollectionInfo, DATABASE_FILE, Database, LEGACY_DATABASE_FILE};
use notechest_i18n::{t, t_args};

use crate::paths::{DataOrigin, DataPaths};

/// How the chosen collection is used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum UseMode {
    /// Copy it into this computer's data folder; the original is not changed.
    #[default]
    Copy,
    /// Open it in its own folder from now on (the "moved data folder" pointer).
    Keep,
}

/// A validated collection the user chose.
#[derive(Clone, Debug)]
pub(crate) struct Found {
    /// The database file.
    pub file: PathBuf,
    /// Its data folder, when the collection can be used where it is: the file is
    /// the one NoteChest opens in that folder (`notechest.db`, or a `cardfile.db`
    /// with no `notechest.db` next to it). Other files (a backup copy, a renamed
    /// file) can only be copied.
    pub folder: Option<PathBuf>,
    /// What it holds.
    pub info: CollectionInfo,
    /// File-sync service whose folder holds it, if any.
    pub sync_service: Option<&'static str>,
    /// It sits on a drive of another operating system.
    pub other_system: bool,
}

/// Why a chosen file or folder cannot be used.
#[derive(Debug)]
pub(crate) enum Rejected {
    /// The folder holds no `notechest.db` or `cardfile.db` (nor does its `data` folder).
    NoCollection,
    /// Not a NoteChest database, damaged, or from a newer version.
    Invalid(notechest_db::DbError),
    /// A database whose first-run setup never finished: no accounts to sign in with.
    NotSetUp,
}

impl Rejected {
    /// The message shown in the wizard.
    pub(crate) fn message(&self) -> String {
        match self {
            Self::NoCollection => t("wizard.existing.error.not_found"),
            Self::Invalid(e) => t_args(
                "wizard.existing.error.invalid",
                &[("error", &e.to_string())],
            ),
            Self::NotSetUp => t("wizard.existing.error.not_set_up"),
        }
    }
}

/// The collection file NoteChest opens in `folder`, if there is one.
fn collection_file(folder: &Path) -> Option<PathBuf> {
    [DATABASE_FILE, LEGACY_DATABASE_FILE]
        .into_iter()
        .map(|name| folder.join(name))
        .find(|file| file.is_file())
}

/// Find and validate the collection at `picked`: a database file, a data folder, or
/// a folder whose `data` subfolder is the data folder (the Windows layout
/// `FittyAr\NoteChest\data`). Reads only; blocking.
pub(crate) fn locate(picked: &Path) -> Result<Found, Rejected> {
    let (file, folder) = if picked.is_dir() {
        let folder = [picked.to_owned(), picked.join("data")]
            .into_iter()
            .find(|dir| notechest_db::has_collection(dir))
            .ok_or(Rejected::NoCollection)?;
        let file = collection_file(&folder).ok_or(Rejected::NoCollection)?;
        (file, Some(folder))
    } else {
        let folder = picked
            .parent()
            .filter(|dir| collection_file(dir).as_deref() == Some(picked))
            .map(Path::to_owned);
        (picked.to_owned(), folder)
    };
    let info = notechest_db::inspect_collection(&file).map_err(Rejected::Invalid)?;
    if !info.initialized {
        return Err(Rejected::NotSetUp);
    }
    let dir = file.parent().map(Path::to_owned).unwrap_or_default();
    let sync_service = DataPaths {
        root: dir.clone(),
        portable: false,
        origin: DataOrigin::Moved,
    }
    .sync_service();
    Ok(Found {
        file,
        folder,
        info,
        sync_service,
        other_system: other_system(&dir),
    })
}

/// Copy the collection in `file` into `paths` (a data folder without a collection)
/// and open the copy, migrating an older one as usual. Blocking.
pub(crate) fn copy_into(file: &Path, paths: &DataPaths) -> anyhow::Result<(Database, AppSettings)> {
    anyhow::ensure!(
        !paths.has_database(),
        "{}",
        t_args(
            "wizard.existing.error.target_exists",
            &[("path", &paths.root.display().to_string())]
        )
    );
    notechest_db::import_collection(file, &paths.db())?;
    let db = Database::open(&paths.db(), Some(&paths.backups()))?;
    let app = db.app_settings()?;
    Ok((db, app))
}

/// Open the collection in its own `folder` (adopting a `cardfile.db` under the new
/// name and migrating an older one, as at any start). The caller then points the
/// next starts at it with [`DataPaths::set_location`]. Blocking.
pub(crate) fn open_in_place(folder: &Path) -> anyhow::Result<(DataPaths, Database, AppSettings)> {
    let paths = DataPaths {
        root: folder.to_owned(),
        portable: false,
        origin: DataOrigin::Moved,
    };
    anyhow::ensure!(
        paths.has_database(),
        "{}",
        t("wizard.existing.error.not_found")
    );
    let db = Database::open(&paths.db(), Some(&paths.backups()))?;
    let app = db.app_settings()?;
    anyhow::ensure!(app.initialized, "{}", t("wizard.existing.error.not_set_up"));
    Ok((paths, db, app))
}

/// Whether `dir` seems to be on a drive of another operating system: a Windows
/// file system mounted on Linux, or a WSL share seen from Windows. Such a folder is
/// only there while the drive is mounted, and the other system may have the same
/// database open.
fn other_system(dir: &Path) -> bool {
    let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_owned());
    wsl_share(&dir) || windows_drive_on_linux(&dir)
}

/// Whether `dir` is on a Windows file system mounted on Linux.
#[cfg(target_os = "linux")]
fn windows_drive_on_linux(dir: &Path) -> bool {
    std::fs::read_to_string("/proc/self/mounts").is_ok_and(|mounts| windows_mount(dir, &mounts))
}

/// Only Linux mounts Windows drives as foreign file systems.
#[cfg(not(target_os = "linux"))]
fn windows_drive_on_linux(_dir: &Path) -> bool {
    false
}

/// Whether the mount holding `dir` (the longest mount point it is under, from the
/// `/proc/self/mounts` text `mounts`) has a Windows file system.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn windows_mount(dir: &Path, mounts: &str) -> bool {
    const WINDOWS_FS: [&str; 6] = ["ntfs", "ntfs3", "fuseblk", "vfat", "exfat", "msdos"];
    mounts
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let point = PathBuf::from(unescape_mount(fields.nth(1)?));
            let kind = fields.next()?;
            dir.starts_with(&point).then_some((point, kind))
        })
        .max_by_key(|(point, _)| point.components().count())
        .is_some_and(|(_, kind)| WINDOWS_FS.contains(&kind))
}

/// `/proc/self/mounts` writes spaces, tabs, new lines and backslashes as octal escapes.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn unescape_mount(field: &str) -> String {
    field
        .replace("\\040", " ")
        .replace("\\011", "\t")
        .replace("\\012", "\n")
        .replace("\\134", "\\")
}

/// Whether `dir` is a Linux distribution's files shared by WSL (`\\wsl$\…`).
fn wsl_share(dir: &Path) -> bool {
    let text = dir.to_string_lossy().to_lowercase().replace('/', "\\");
    let text = text
        .strip_prefix("\\\\?\\unc\\")
        .map_or(text.clone(), |rest| format!("\\\\{rest}"));
    text.starts_with("\\\\wsl$\\") || text.starts_with("\\\\wsl.localhost\\")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A set-up collection with one card in `dir/name`.
    fn collection(dir: &Path, name: &str) -> PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        let file = dir.join(name);
        let db = Database::open(&file, None).unwrap();
        let user = db.create_user("alice", "Alice", None, true).unwrap();
        db.create_card(
            &notechest_core::Actor::user(user.id),
            notechest_core::NewCard {
                title: "From the other computer".into(),
                content: "{}".into(),
                plain_text: "From the other computer".into(),
                lock_mode: notechest_core::LockMode::None,
            },
        )
        .unwrap();
        let mut app = db.app_settings().unwrap();
        app.initialized = true;
        db.save_app_settings(&app).unwrap();
        file
    }

    #[test]
    fn a_database_file_or_its_folder_is_found_and_can_be_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("NoteChest").join("data");
        let file = collection(&data, "notechest.db");
        for picked in [&file, &data, &tmp.path().join("NoteChest")] {
            let found = locate(picked).unwrap();
            assert_eq!(found.file, file, "picked {}", picked.display());
            assert_eq!(found.folder.as_deref(), Some(data.as_path()));
            assert_eq!(found.info.cards, 1);
        }
    }

    #[test]
    fn a_legacy_cardfile_database_is_accepted() {
        let tmp = tempfile::tempdir().unwrap();
        let file = collection(tmp.path(), "cardfile.db");
        let found = locate(&file).unwrap();
        assert_eq!(found.folder.as_deref(), Some(tmp.path()));
        assert_eq!(locate(tmp.path()).unwrap().file, file);
    }

    #[test]
    fn other_files_can_only_be_copied() {
        let tmp = tempfile::tempdir().unwrap();
        let backup = collection(&tmp.path().join("backups"), "notechest-manual-1.db");
        assert!(locate(&backup).unwrap().folder.is_none());
        // A cardfile.db next to a notechest.db is not what that folder opens.
        let both = tmp.path().join("both");
        collection(&both, "notechest.db");
        let legacy = collection(&both, "cardfile.db");
        assert!(locate(&legacy).unwrap().folder.is_none());
    }

    #[test]
    fn invalid_files_and_empty_folders_are_rejected() {
        let tmp = tempfile::tempdir().unwrap();
        let text = tmp.path().join("notechest.db");
        std::fs::write(&text, b"not a database").unwrap();
        assert!(matches!(locate(&text), Err(Rejected::Invalid(_))));
        let empty = tmp.path().join("empty");
        std::fs::create_dir(&empty).unwrap();
        assert!(matches!(locate(&empty), Err(Rejected::NoCollection)));
        let blank = tmp.path().join("blank");
        std::fs::create_dir(&blank).unwrap();
        drop(Database::open(&blank.join("notechest.db"), None).unwrap());
        assert!(matches!(locate(&blank), Err(Rejected::NotSetUp)));
        for rejected in [Rejected::NoCollection, Rejected::NotSetUp] {
            assert!(!rejected.message().is_empty());
        }
    }

    #[test]
    fn copying_creates_this_computers_collection_and_keeps_the_original() {
        let tmp = tempfile::tempdir().unwrap();
        let source = collection(&tmp.path().join("windows"), "cardfile.db");
        let bytes = std::fs::read(&source).unwrap();
        let paths = DataPaths {
            root: tmp.path().join("FittyAr").join("NoteChest"),
            portable: false,
            origin: DataOrigin::Standard,
        };
        let (db, app) = copy_into(&source, &paths).unwrap();
        assert!(app.initialized);
        assert_eq!(db.list_users().unwrap()[0].username, "alice");
        assert!(paths.db().is_file());
        assert_eq!(std::fs::read(&source).unwrap(), bytes);
        drop(db);
        // Never over a collection that is already there.
        let again = copy_into(&source, &paths).unwrap_err();
        assert!(
            again
                .to_string()
                .contains(&paths.root.display().to_string())
        );
    }

    #[test]
    fn keeping_opens_the_collection_in_its_folder_and_adopts_the_old_name() {
        let tmp = tempfile::tempdir().unwrap();
        let folder = tmp.path().join("Shared");
        collection(&folder, "cardfile.db");
        let (paths, db, app) = open_in_place(&folder).unwrap();
        assert!(app.initialized);
        assert_eq!(paths.root, folder);
        assert_eq!(paths.origin, DataOrigin::Moved);
        assert!(paths.db().is_file(), "renamed to notechest.db on open");
        assert_eq!(db.list_users().unwrap()[0].username, "alice");
        drop(db);
        let empty = tmp.path().join("empty");
        std::fs::create_dir(&empty).unwrap();
        assert!(open_in_place(&empty).is_err());
        assert!(!empty.join("notechest.db").exists(), "nothing created");
    }

    #[test]
    fn windows_drives_and_wsl_shares_are_recognised() {
        let mounts = "/dev/nvme0n1p2 / ext4 rw 0 0\n\
                      /dev/nvme0n1p3 /mnt/Windows ntfs3 rw 0 0\n\
                      /dev/sda1 /media/me/My\\040Drive fuseblk rw 0 0\n\
                      /dev/sdb1 /mnt/Windows/linux ext4 rw 0 0\n";
        let on = |p: &str| windows_mount(Path::new(p), mounts);
        assert!(on(
            "/mnt/Windows/Users/me/AppData/Roaming/FittyAr/NoteChest/data"
        ));
        assert!(on("/media/me/My Drive/NoteChest"));
        assert!(!on("/home/me/.local/share/FittyAr/NoteChest"));
        // The most specific mount wins.
        assert!(!on("/mnt/Windows/linux/notes"));
        assert!(wsl_share(Path::new(r"\\wsl$\Ubuntu\home\me")));
        assert!(wsl_share(Path::new(r"\\?\UNC\wsl.localhost\Debian\home")));
        assert!(!wsl_share(Path::new(r"C:\Users\me\AppData")));
    }
}
