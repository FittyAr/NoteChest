//! The user's telemetry choices, kept in `telemetry.json` in the data folder.
//!
//! It is a device setting, not a per-user one: it is read before anyone signs in
//! (the panic hook needs it from the first instant), and the data it allows is about
//! the app on this computer, never about a user or their cards.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// File name inside the data folder.
const FILE: &str = "telemetry.json";

/// What the user allows NoteChest to send. Everything is off until they turn it on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Consent {
    /// Send a report when NoteChest crashes or logs an error.
    pub crash_reports: bool,
    /// Send one anonymous ping a day (version, system, language).
    pub usage_stats: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Stored {
    pub version: u32,
    /// `None` until the user answers the question (or changes a setting).
    pub consent: Option<Consent>,
    /// Days since 1970-01-01 (UTC) of the last ping that was delivered.
    pub last_ping_day: Option<u64>,
}

impl Stored {
    pub fn path(root: &Path) -> PathBuf {
        root.join(FILE)
    }

    /// The saved choices, or "never asked" when the file is missing or unreadable:
    /// a damaged file never turns sending on.
    pub fn load(root: &Path) -> Self {
        std::fs::read(Self::path(root))
            .ok()
            .and_then(|b| serde_json::from_slice::<Self>(&b).ok())
            .filter(|s| s.version == 1)
            .unwrap_or_default()
    }

    /// Write the file atomically (a crash never leaves it half written).
    pub fn save(&self, root: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(root)?;
        let mut tmp = tempfile::NamedTempFile::new_in(root)?;
        let stored = Self {
            version: 1,
            ..self.clone()
        };
        serde_json::to_writer_pretty(&mut tmp, &stored)?;
        tmp.flush()?;
        tmp.as_file().sync_all()?;
        tmp.persist(Self::path(root)).map_err(|e| e.error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_or_damaged_file_sends_nothing() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Stored::load(dir.path()).consent.is_none());
        std::fs::write(Stored::path(dir.path()), b"{not json").unwrap();
        assert!(Stored::load(dir.path()).consent.is_none());
    }

    #[test]
    fn round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let stored = Stored {
            version: 1,
            consent: Some(Consent {
                crash_reports: true,
                usage_stats: false,
            }),
            last_ping_day: Some(20_000),
        };
        stored.save(dir.path()).unwrap();
        let back = Stored::load(dir.path());
        assert_eq!(back.consent, stored.consent);
        assert_eq!(back.last_ping_day, Some(20_000));
    }
}
