//! Exchanging changes with every place at once.

use std::collections::HashMap;
use std::sync::Arc;

use notechest_core::{CardId, User};
use notechest_db::Database;
use notechest_i18n::t;
use notechest_sync::{Engine, FolderStore, OtherVersion, Report, SyncError, SyncResult};
use notechest_transport::DavError;

use crate::net::{Net, PeerRound};
use crate::places::{SyncDav, SyncFolder, open_dav};
use crate::setup::conflicts_of;
use crate::text::describe;

/// What a round works with.
pub struct Ready {
    /// The vault.
    pub engine: Engine,
    /// The folder to use now, if any.
    pub folder: Option<SyncFolder>,
    /// The server to use now, if any.
    pub dav: Option<SyncDav>,
    /// The network, if this device takes part.
    pub net: Option<Arc<Net>>,
}

/// What a round left.
pub struct Round {
    by_folder: Option<SyncResult<Report>>,
    by_dav: Option<SyncResult<Report>>,
    by_net: PeerRound,
    /// The cards with several versions.
    pub conflicts: HashMap<CardId, Vec<OtherVersion>>,
    /// The user who syncs, who may have changed on another device.
    pub user: Option<User>,
}

/// A round, for the user.
pub struct Outcome {
    /// What it did, unless nothing worked.
    pub report: Option<Report>,
    /// Another device or the server was there.
    pub reached: bool,
    /// What went wrong with the folder or the devices.
    pub problem: Option<SyncError>,
    /// What the server said. `None` if it was not asked.
    pub dav: Option<Result<(), DavTrouble>>,
}

/// Why the server could not be used.
pub struct DavTrouble {
    /// Text for the user.
    pub text: String,
    /// It did not take the password. It must not be tried again until the user says so:
    /// servers lock accounts after some tries.
    pub locked: bool,
}

/// Count what one of the stores brought.
fn add(report: &mut Report, store: &Report) {
    report.received += store.received;
    report.unreadable += store.unreadable;
    report.missing += store.missing;
    // It is about this device, not about the store.
    report.missing_attachments = store.missing_attachments;
}

impl Ready {
    /// Send and receive everywhere.
    pub fn round(self, db: &Database) -> SyncResult<Round> {
        let engine = &self.engine;
        let by_folder = self
            .folder
            .map(|f| engine.sync(&f.store, &FolderStore::new(&f.path)));
        let by_net = self.net.as_ref().map(|n| n.round()).unwrap_or_default();
        if let Some(net) = self
            .net
            .filter(|_| self.dav.is_some() && by_net.report.received > 0)
        {
            // A server that does not answer takes seconds: what is already here can be seen.
            net.show_now();
        }
        // Last: it may be the slowest.
        let by_dav = self
            .dav
            .map(|d| engine.sync(&d.store, &open_dav(engine, &d)?));
        Ok(Round {
            by_folder,
            by_dav,
            by_net,
            conflicts: conflicts_of(engine)?,
            user: Engine::info(db)?.and_then(|i| db.user(i.user).ok()),
        })
    }

    /// Whether something changed here that some place does not have. Cheap.
    pub fn has_news(&self) -> SyncResult<bool> {
        let stores = [
            self.folder.as_ref().map(|f| &f.store),
            self.dav.as_ref().map(|d| &d.store),
        ];
        for store in stores.into_iter().flatten() {
            if self.engine.has_news(store)? {
                return Ok(true);
            }
        }
        Ok(self.net.as_ref().is_some_and(|n| n.has_news()))
    }

    /// Send the last changes before leaving, only where there are any.
    pub fn last_changes(self) {
        let engine = &self.engine;
        let warn = |e: SyncError| tracing::warn!("sync before leaving: {e}");
        if let Some(folder) = &self.folder
            && engine.has_news(&folder.store).unwrap_or(false)
        {
            let store = FolderStore::new(&folder.path);
            let _ = engine.sync(&folder.store, &store).map_err(warn);
        }
        if let Some(net) = self.net.as_ref().filter(|n| n.has_news()) {
            net.round();
        }
        if let Some(dav) = &self.dav
            && engine.has_news(&dav.store).unwrap_or(false)
        {
            let done = open_dav(engine, dav).and_then(|store| engine.sync(&dav.store, &store));
            let _ = done.map_err(warn);
        }
    }
}

impl Round {
    /// Put together what the places said.
    pub fn outcome(self) -> Outcome {
        let mut reached = self.by_net.reached;
        let mut report = self.by_net.report;
        let dav = self.by_dav.map(|result| match result {
            Ok(dav) => {
                reached = true;
                add(&mut report, &dav);
                Ok(())
            }
            Err(e) => {
                tracing::warn!("sync with the server: {e}");
                Err(DavTrouble::of(&e))
            }
        });
        let problem = match self.by_folder {
            Some(Ok(folder)) => {
                add(&mut report, &folder);
                self.by_net.problem
            }
            Some(Err(e)) => Some(e),
            None => self.by_net.problem,
        };
        Outcome {
            report: (reached || problem.is_none()).then_some(report),
            reached,
            problem,
            dav,
        }
    }
}

impl DavTrouble {
    fn of(e: &SyncError) -> Self {
        let locked =
            matches!(e, SyncError::Io(io) if matches!(DavError::of(io), Some(DavError::Login)));
        let mut text = describe(e);
        if locked {
            text = format!("{text} {}", t("sync.dav.paused"));
        }
        Self { text, locked }
    }
}
