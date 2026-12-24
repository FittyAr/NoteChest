//! Setting up a vault, one sync round, and conflicts.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use notechest_core::{CardId, Millis, UserId, order};
use notechest_db::{Database, SyncCard, SyncObjectStatus, SyncTx};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::clock::{Clock, DeviceId, Dot};
use crate::peers::Talks;
use crate::session::{self, CLOCK, RECOVERY, RETIRED, STORES, Session, USER, VAULT, load};
use crate::state::{Body, CardState};
use crate::vault::{BLOBS, Batch, CHANGES, Mark, ObjectName, Vault};
use crate::{RecoveryPhrase, Store, SyncError, SyncResult, VaultKey};

/// Entities in one object, at most.
pub(crate) const BATCH_ENTITIES: i64 = 100;
/// Text in one object, roughly (bytes). A bigger card goes alone.
pub(crate) const BATCH_BYTES: usize = 1024 * 1024;
/// Objects with little left in them, before they are packed together.
const MAX_SPARSE_OBJECTS: usize = 32;
/// How long attachments nobody uses stay in the stores (ms). Another device may have chosen,
/// before knowing they were dropped, a version that needs them and that it has yet to
/// download.
const UNUSED_ATTACHMENTS_KEPT: Millis = 30 * 24 * 3_600_000;
/// Objects of a device another copy can recognise as common.
const MARKS: usize = 16;

/// Which vault a collection belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Info {
    /// The vault.
    pub vault: Uuid,
    /// The local user whose cards are synced.
    pub user: UserId,
    /// This copy of the collection.
    pub device: DeviceId,
}

/// What a round did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Files of changes written.
    pub sent: usize,
    /// Files of changes read.
    pub received: usize,
    /// Files that could not be read: damaged, or still arriving. They are tried again.
    pub unreadable: usize,
    /// Files other devices wrote that are not in the store.
    pub missing: usize,
    /// Attachments that have not arrived.
    pub missing_attachments: usize,
    /// Cards with versions to choose from.
    pub conflicts: usize,
    /// Another copy of this database was found, so this one became a separate device.
    pub was_cloned: bool,
}

/// A card with versions written without knowing each other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// Card id (UUID text).
    pub card: String,
    /// The versions that are not shown, latest first.
    pub others: Vec<OtherVersion>,
}

/// A version that is not shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OtherVersion {
    /// Identifies it for [`Resolution::Use`].
    pub id: Dot,
    /// When it was written (ms).
    pub at: Millis,
    /// Its text. Encrypted like any encrypted card if the card is.
    pub body: Body,
}

/// What to do with the versions of a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    /// Keep the one shown and drop the others.
    Keep,
    /// Show another one and drop the rest.
    Use(Dot),
    /// Keep the one shown and make a card of each of the others. An encrypted version is
    /// tied to its card, so this needs [`SyncError::Locked`] handled: unlock, then create
    /// the card and [`Self::Keep`].
    KeepBoth,
}

/// What the last object read of a device says it has in a store.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Published {
    seq: i64,
    live: Vec<i64>,
}

/// The sync engine of one collection.
#[derive(Clone, Debug)]
pub struct Engine {
    pub(crate) db: Database,
    pub(crate) vault: Vault,
    /// One round at a time.
    pub(crate) round: Arc<Mutex<()>>,
    unused_kept: Millis,
    pub(crate) talks: Talks,
}

fn info(tx: &mut SyncTx<'_>) -> SyncResult<Option<Info>> {
    let (Some(vault), Some(user)) = (tx.meta(VAULT)?, tx.meta(USER)?) else {
        return Ok(None);
    };
    let clock: Clock = load(tx, CLOCK)?.ok_or(SyncError::NotSetUp)?;
    let corrupt = |what: &str| notechest_db::DbError::Corrupt(what.into());
    Ok(Some(Info {
        vault: vault.parse().map_err(|_| corrupt("sync vault"))?,
        user: user.parse().map_err(|_| corrupt("sync user"))?,
        device: clock.device,
    }))
}

impl Engine {
    /// How sync is set up here, if it is.
    pub fn info(db: &Database) -> SyncResult<Option<Info>> {
        db.sync_tx(info)
    }

    /// Start a vault with the cards of `user` in an empty store. Only `phrase` recovers it, and
    /// it is not kept anywhere: the user must have written it down before.
    pub fn create(
        db: &Database,
        user: UserId,
        store_id: &str,
        store: &dyn Store,
        phrase: &RecoveryPhrase,
    ) -> SyncResult<Self> {
        if Self::info(db)?.is_some() {
            return Err(SyncError::AlreadySetUp);
        }
        let vault = Vault {
            id: Uuid::now_v7(),
            key: VaultKey::generate()?,
        };
        let recovery = vault.seal_recovery(phrase, user)?;
        let vault = Vault::create(store, vault, &recovery)?;
        Self::set_up(db, vault, user, Some(store_id), &recovery, |tx| {
            Ok(tx.mark_all_dirty(user)?)
        })
    }

    /// Join a vault with its phrase. The collection of `user` must be empty; it takes the
    /// identity, the lock password and the cards of the vault. `disposable` cards (the one that
    /// welcomes a new user) do not count, and are removed.
    pub fn join(
        db: &Database,
        user: UserId,
        store_id: &str,
        store: &dyn Store,
        phrase: &RecoveryPhrase,
        disposable: &[CardId],
    ) -> SyncResult<Self> {
        if Self::info(db)?.is_some() {
            return Err(SyncError::AlreadySetUp);
        }
        let (vault, owner, recovery) = Vault::recover(store, phrase)?;
        Self::set_up(db, vault, owner, Some(store_id), &recovery, |tx| {
            Self::adopt(tx, user, owner, disposable)
        })
    }

    /// Give the empty collection of `user` to `owner`.
    pub(crate) fn adopt(
        tx: &mut SyncTx<'_>,
        user: UserId,
        owner: UserId,
        disposable: &[CardId],
    ) -> SyncResult<()> {
        for card in disposable {
            tx.purge_card(&card.to_string())?;
        }
        if !tx.is_empty(user)? {
            return Err(SyncError::NotEmpty);
        }
        tx.adopt_user_id(user, owner)?;
        tx.clear_all_dirty()?;
        Ok(())
    }

    pub(crate) fn set_up(
        db: &Database,
        vault: Vault,
        user: UserId,
        store_id: Option<&str>,
        recovery: &[u8],
        prepare: impl FnOnce(&mut SyncTx<'_>) -> SyncResult<()>,
    ) -> SyncResult<Self> {
        db.sync_tx(|tx| {
            tx.set_meta(VAULT, &vault.id.to_string())?;
            tx.set_meta(USER, &user.to_string())?;
            tx.set_meta(STORES, &serde_json::to_string(store_id.as_slice())?)?;
            tx.set_meta(RECOVERY, &serde_json::to_string(recovery)?)?;
            let clock = Clock::new(DeviceId(Uuid::now_v7()));
            tx.set_meta(CLOCK, &serde_json::to_string(&clock)?)?;
            prepare(tx)
        })?;
        Ok(Self {
            db: db.clone(),
            vault,
            round: Arc::default(),
            unused_kept: UNUSED_ATTACHMENTS_KEPT,
            talks: Talks::default(),
        })
    }

    /// Continue with the vault this collection already belongs to.
    pub fn open(db: &Database, key: VaultKey) -> SyncResult<Self> {
        let info = Self::info(db)?.ok_or(SyncError::NotSetUp)?;
        Ok(Self {
            db: db.clone(),
            vault: Vault {
                id: info.vault,
                key,
            },
            round: Arc::default(),
            unused_kept: UNUSED_ATTACHMENTS_KEPT,
            talks: Talks::default(),
        })
    }

    /// Like [`Self::open`] with the recovery phrase, where the key is not at hand: the
    /// database moved to another computer, or there is no credential store.
    pub fn unlock(db: &Database, phrase: &RecoveryPhrase) -> SyncResult<Self> {
        let info = Self::info(db)?.ok_or(SyncError::NotSetUp)?;
        let recovery: Vec<u8> = db
            .sync_tx(|tx| load(tx, RECOVERY))?
            .ok_or(SyncError::NotSetUp)?;
        let (vault, _) = Vault::open_recovery(info.vault, &recovery, phrase)?;
        Self::open(db, vault.key)
    }

    /// Change how long attachments nobody uses stay in the stores (30 days). With less,
    /// a device that was offline meanwhile may miss one it still needs.
    #[must_use]
    pub fn keep_unused_attachments(mut self, ms: Millis) -> Self {
        self.unused_kept = ms;
        self
    }

    /// The vault key, for the system's credential store.
    pub fn key(&self) -> &VaultKey {
        &self.vault.key
    }

    /// Use one more store: an empty one, or one that already has this vault.
    pub fn add_store(&self, store_id: &str, store: &dyn Store) -> SyncResult<()> {
        let _round = self.round.lock();
        match Vault::id_in(store) {
            Ok(id) if id == self.vault.id => {}
            Ok(_) => return Err(SyncError::OtherVault),
            Err(SyncError::NoVault) => {
                let recovery: Vec<u8> = self
                    .db
                    .sync_tx(|tx| load(tx, RECOVERY))?
                    .ok_or(SyncError::NotSetUp)?;
                Vault::create(store, self.vault.clone(), &recovery)?;
            }
            Err(e) => return Err(e),
        }
        session::run(&self.db, |s| {
            if s.stores.insert(store_id.to_owned()) {
                s.tx.queue_all(store_id)?;
                s.save_stores()?;
            }
            Ok(())
        })
    }

    /// Use `store` instead of the one called `old`. If it is the same one in another place
    /// (a drive with a new letter), it goes on as it was, still called `old`; otherwise it is
    /// a new store called `new`. Returns the name in use.
    pub fn move_store(&self, old: &str, new: &str, store: &dyn Store) -> SyncResult<String> {
        if Vault::id_in(store).is_ok_and(|id| id == self.vault.id) {
            let own = self.db.sync_tx(|tx| tx.objects(old))?;
            let files = store.list(CHANGES)?;
            if own.iter().any(|o| files.contains(&o.name)) {
                return Ok(old.to_owned());
            }
        }
        self.add_store(new, store)?;
        let _round = self.round.lock();
        session::run(&self.db, |s| {
            s.stores.remove(old);
            s.save_stores()?;
            Ok(s.tx.forget_store(old)?)
        })?;
        Ok(new.to_owned())
    }

    /// Stop using a store. What is in it stays there.
    pub fn remove_store(&self, store_id: &str) -> SyncResult<()> {
        let _round = self.round.lock();
        session::run(&self.db, |s| {
            s.stores.remove(store_id);
            s.save_stores()?;
            Ok(s.tx.forget_store(store_id)?)
        })
    }

    /// Whether something changed here that a store does not have. Cheap.
    pub fn has_news(&self, store_id: &str) -> SyncResult<bool> {
        Ok(self.db.sync_tx(|tx| tx.has_news(store_id))?)
    }

    /// Stop using sync in this collection. Cards stay here and in the stores.
    pub fn leave(self) -> SyncResult<()> {
        let _round = self.round.lock();
        Self::forget(&self.db)
    }

    /// The same without the key of the vault. Nobody can choose between the versions of a card
    /// afterwards, so each becomes a card. Not encrypted ones: they are tied to their card, and
    /// only the one shown stays.
    pub fn forget(db: &Database) -> SyncResult<()> {
        session::run(db, |s| {
            for card in s.tx.conflicted_cards()? {
                let Some(state) = s.card_state(&card)? else {
                    continue;
                };
                if state.versions.iter().any(|v| v.encrypted || v.sealed) {
                    continue;
                }
                Self::keep_both(s, &card, state)?;
            }
            Ok(())
        })?;
        db.sync_tx(|tx| Ok(tx.reset()?))
    }

    // ── a round ──────────────────────────────────────────────────────────────

    /// Send what changed here and bring what changed elsewhere.
    ///
    /// It can be interrupted at any point: the next round continues, and repeating work is
    /// harmless.
    pub fn sync(&self, store_id: &str, store: &dyn Store) -> SyncResult<Report> {
        let _round = self.round.lock();
        // An unmounted drive looks like an empty folder: never start over in it.
        if Vault::id_in(store)? != self.vault.id {
            return Err(SyncError::OtherVault);
        }
        session::run(&self.db, |s| {
            // A restored backup may be from before this store was in use.
            if s.stores.insert(store_id.to_owned()) {
                s.tx.queue_all(store_id)?;
                s.save_stores()?;
            }
            Ok(())
        })?;
        let mut report = Report::default();
        let restoring = self.start_restoring()?;
        // A copy of this database may only show once its changes are read; then the round
        // starts again as another device.
        while !self.exchange(store_id, store, &mut report)? {}
        if restoring {
            self.finish_restoring()?;
            while !self.exchange(store_id, store, &mut report)? {}
        }
        self.exchange_reaches(store)?;
        (report.conflicts, report.missing_attachments) = session::run(&self.db, |s| {
            Ok((s.tx.conflicted_cards()?.len(), s.tx.wanted_blobs()?.len()))
        })?;
        Ok(report)
    }

    /// Returns `false` if it has to be repeated with the new identity of this device.
    fn exchange(&self, store_id: &str, store: &dyn Store, report: &mut Report) -> SyncResult<bool> {
        let listed: BTreeMap<String, ObjectName> = store
            .list(CHANGES)?
            .into_iter()
            .filter_map(|name| ObjectName::parse(&name).map(|parsed| (name, parsed)))
            .collect();
        if !self.check_identity(store_id, store, &listed, report)? {
            return Ok(true);
        }
        let mut blobs: BTreeSet<String> = store
            .list(BLOBS)?
            .into_iter()
            .map(|name| format!("{BLOBS}/{name}"))
            .collect();
        // Attachments go before the cards that use them, and local changes before the
        // incoming ones, which may drop an attachment that only this device has.
        self.send_blobs(store, &mut blobs)?;
        self.send(store_id, store, report)?;
        if !self.receive(store_id, store, &listed, report)? {
            self.renew_identity(0, report)?;
            return Ok(false);
        }
        self.receive_blobs(store, &blobs)?;
        self.send_blobs(store, &mut blobs)?;
        self.send(store_id, store, report)?;
        self.clean(store_id, store, &listed)?;
        Ok(true)
    }

    fn renew_identity(&self, last: u64, report: &mut Report) -> SyncResult<()> {
        tracing::info!("another copy of this collection was found; using a new device identity");
        session::run(&self.db, |s| s.renew_identity(last))?;
        report.was_cloned = true;
        Ok(())
    }

    /// Look for objects with this device's name that it did not write. They come from a
    /// copy of the database (a cloned disk, a restored backup), and two devices must not
    /// share an identity: each would take the other's changes for its own. Returns whether
    /// the round can go on.
    fn check_identity(
        &self,
        store_id: &str,
        store: &dyn Store,
        listed: &BTreeMap<String, ObjectName>,
        report: &mut Report,
    ) -> SyncResult<bool> {
        let (device, own) =
            session::run(&self.db, |s| Ok((s.clock.device, s.tx.objects(store_id)?)))?;
        let tag = self.vault.device_name(device);
        let foreign = listed
            .iter()
            .filter(|(name, parsed)| parsed.device == tag && !own.iter().any(|o| o.name == **name))
            .min_by_key(|(_, parsed)| parsed.seq);
        let Some((name, _)) = foreign else {
            return Ok(true);
        };
        let path = format!("{CHANGES}/{name}");
        let Some(file) = store.get(&path)? else {
            report.missing += 1;
            return Ok(false);
        };
        let batch = match self.read_batch(&path, &file) {
            Ok(batch) => batch,
            Err(SyncError::NewerFormat) => return Err(SyncError::NewerFormat),
            Err(_) => {
                report.unreadable += 1;
                return Ok(false);
            }
        };
        // Up to the last object both know, the changes are the same.
        let last = batch
            .marks
            .iter()
            .filter(|mark| own.iter().any(|o| o.name == mark.name))
            .map(|mark| mark.n)
            .max()
            .unwrap_or(0);
        self.renew_identity(last, report)?;
        Ok(true)
    }

    fn read_batch(&self, path: &str, file: &[u8]) -> SyncResult<Batch> {
        Ok(serde_json::from_slice(&self.vault.open(path, file)?)?)
    }

    /// Write everything queued for a store.
    fn send(&self, store_id: &str, store: &dyn Store, report: &mut Report) -> SyncResult<()> {
        // Leftovers of an interrupted round. What they had is still queued.
        let own = self.db.sync_tx(|tx| tx.objects(store_id))?;
        for object in &own {
            if object.status == SyncObjectStatus::Uploading {
                store.delete(&format!("{CHANGES}/{}", object.name))?;
                self.db
                    .sync_tx(|tx| tx.object_deleted(store_id, &object.name))?;
            }
        }
        while let Some((name, batch, sent)) = self.next_batch(store_id)? {
            let path = format!("{CHANGES}/{name}");
            let content = zeroize::Zeroizing::new(serde_json::to_vec(&batch)?);
            store.put(&path, &self.vault.seal(&path, &content)?)?;
            self.db.sync_tx(|tx| {
                tx.object_uploaded(store_id, &name)?;
                for (kind, id, generation) in &sent {
                    tx.unqueue(store_id, kind, id, *generation)?;
                }
                Ok::<_, notechest_db::DbError>(())
            })?;
            report.sent += 1;
        }
        Ok(())
    }

    /// Prepare an object with what is queued and record it, so that it is known as ours
    /// before anyone can see it.
    #[allow(clippy::type_complexity)]
    fn next_batch(
        &self,
        store_id: &str,
    ) -> SyncResult<Option<(String, Batch, Vec<(String, String, i64)>)>> {
        session::run(&self.db, |s| {
            let (entities, sent) = s.queued_entities(store_id, BATCH_ENTITIES, BATCH_BYTES)?;
            if entities.is_empty() {
                return Ok(None);
            }
            let own = s.tx.objects(store_id)?;
            let seq = own.last().map_or(1, |o| o.seq + 1);
            let name = ObjectName::new(&self.vault.device_name(s.clock.device), seq).to_string();
            let items: Vec<_> = sent
                .iter()
                .map(|(kind, id, _)| (kind.clone(), id.clone()))
                .collect();
            let counter = i64::try_from(s.clock.counter).unwrap_or(i64::MAX);
            s.tx.add_object(store_id, &name, seq, counter, &items)?;
            let live = live_objects(s.tx, store_id)?;
            let mut marks: Vec<Mark> = own
                .iter()
                .rev()
                .take(MARKS - 1)
                .map(|o| Mark {
                    name: o.name.clone(),
                    n: u64::try_from(o.counter).unwrap_or(0),
                })
                .collect();
            marks.push(Mark {
                name: name.clone(),
                n: s.clock.counter,
            });
            let retired: Vec<DeviceId> = load(s.tx, RETIRED)?.unwrap_or_default();
            let retired = retired.iter().map(|d| self.vault.device_name(*d)).collect();
            let batch = Batch {
                live: own
                    .iter()
                    .filter(|o| live.contains_key(&o.name))
                    .map(|o| o.seq)
                    .chain([seq])
                    .collect(),
                marks,
                retired,
                entities,
            };
            Ok(Some((name, batch, sent)))
        })
    }

    /// Merge the objects of other devices that are new. Returns `false`, without merging,
    /// if one shows that a copy of this database is using the identity of this device.
    fn receive(
        &self,
        store_id: &str,
        store: &dyn Store,
        listed: &BTreeMap<String, ObjectName>,
        report: &mut Report,
    ) -> SyncResult<bool> {
        let (tag, seen) = session::run(&self.db, |s| {
            Ok((self.vault.device_name(s.clock.device), s.tx.seen(store_id)?))
        })?;
        let mut newer = false;
        let mut devices = BTreeSet::new();
        for (name, parsed) in listed {
            if parsed.device == tag {
                continue;
            }
            devices.insert(&parsed.device);
            if seen.contains(name) {
                continue;
            }
            let path = format!("{CHANGES}/{name}");
            // Replaced since it was listed: its content is in a later one.
            let Some(file) = store.get(&path)? else {
                continue;
            };
            let batch = match self.read_batch(&path, &file) {
                Ok(batch) => batch,
                Err(SyncError::NewerFormat) => {
                    newer = true;
                    continue;
                }
                Err(e) => {
                    tracing::warn!("a sync file could not be read: {e}");
                    report.unreadable += 1;
                    continue;
                }
            };
            let merged = session::run(&self.db, |s| {
                if s.is_impersonated(&batch.entities)? {
                    return Ok(false);
                }
                s.merge(batch.entities, store_id)?;
                s.tx.set_seen(store_id, name)?;
                let key = published_key(store_id, &parsed.device);
                let known: Published = load(s.tx, &key)?.unwrap_or_default();
                if parsed.seq > known.seq {
                    let published = Published {
                        seq: parsed.seq,
                        live: batch.live,
                    };
                    s.tx.set_meta(&key, &serde_json::to_string(&published)?)?;
                }
                for device in &batch.retired {
                    let last = Published {
                        seq: i64::MAX,
                        live: Vec::new(),
                    };
                    let key = published_key(store_id, device);
                    s.tx.set_meta(&key, &serde_json::to_string(&last)?)?;
                }
                Ok(true)
            })?;
            if !merged {
                return Ok(false);
            }
            report.received += 1;
        }
        report.missing += session::run(&self.db, |s| {
            let mut missing = 0;
            for device in devices {
                let published: Published =
                    load(s.tx, &published_key(store_id, device))?.unwrap_or_default();
                let here = |seq: i64| listed.values().any(|o| o.device == *device && o.seq == seq);
                missing += published.live.iter().filter(|seq| !here(**seq)).count();
            }
            for name in &seen {
                if !listed.contains_key(name) {
                    s.tx.unsee(store_id, name)?;
                }
            }
            Ok(missing)
        })?;
        if newer {
            return Err(SyncError::NewerFormat);
        }
        Ok(true)
    }

    /// Upload attachments the store does not have. All of them are checked every time: one
    /// may have been deleted by a device that did not know this one uses it.
    fn send_blobs(&self, store: &dyn Store, there: &mut BTreeSet<String>) -> SyncResult<()> {
        let mine = session::run(&self.db, |s| Ok(s.tx.owned_blobs(s.user)?))?;
        for id in mine {
            let path = self.vault.blob_path(&id);
            if there.contains(&path) {
                continue;
            }
            if let Some(blob) = self.db.sync_tx(|tx| tx.blob(&id))? {
                store.put(&path, &self.vault.seal_blob(&path, &blob)?)?;
                there.insert(path);
            }
        }
        Ok(())
    }

    /// Download the attachments synced cards need.
    fn receive_blobs(&self, store: &dyn Store, there: &BTreeSet<String>) -> SyncResult<()> {
        for id in self.db.sync_tx(|tx| tx.wanted_blobs())? {
            let path = self.vault.blob_path(&id);
            if !there.contains(&path) {
                continue;
            }
            let Some(file) = store.get(&path)? else {
                continue;
            };
            match self.vault.open_blob(&path, &file) {
                Ok(blob) => {
                    session::run(&self.db, |s| Ok(s.tx.receive_blob(&id, &blob)?))?;
                }
                Err(SyncError::NewerFormat) => return Err(SyncError::NewerFormat),
                Err(e) => tracing::warn!("a synced attachment could not be read: {e}"),
            }
        }
        Ok(())
    }

    /// Delete own objects whose content is all in later ones, and unused attachments.
    fn clean(
        &self,
        store_id: &str,
        store: &dyn Store,
        listed: &BTreeMap<String, ObjectName>,
    ) -> SyncResult<()> {
        let (own, live, unused) = session::run(&self.db, |s| {
            let mut unused = Vec::new();
            let until = notechest_core::now_millis() - self.unused_kept;
            for id in s.tx.queued_drops(store_id, until)? {
                unused.push((s.tx.blob_in_use(&id)?, id));
            }
            Ok((
                s.tx.objects(store_id)?,
                live_objects(s.tx, store_id)?,
                unused,
            ))
        })?;
        for object in own {
            let back =
                object.status == SyncObjectStatus::Deleted && listed.contains_key(&object.name);
            let superseded =
                object.status == SyncObjectStatus::Uploaded && !live.contains_key(&object.name);
            if back || superseded {
                store.delete(&format!("{CHANGES}/{}", object.name))?;
                self.db
                    .sync_tx(|tx| tx.object_deleted(store_id, &object.name))?;
            }
        }
        for (in_use, id) in unused {
            if !in_use {
                store.delete(&self.vault.blob_path(&id))?;
            }
            self.db.sync_tx(|tx| tx.unqueue_drop(store_id, &id))?;
        }
        let few = usize::try_from(BATCH_ENTITIES).unwrap_or(0) / 4;
        let sparse: Vec<_> = live.values().filter(|items| items.len() < few).collect();
        if sparse.len() > MAX_SPARSE_OBJECTS {
            // Packed together in the next round, and then deleted.
            self.db.sync_tx(|tx| {
                for (kind, id) in sparse.into_iter().flatten() {
                    tx.queue(store_id, kind, id)?;
                }
                Ok::<_, notechest_db::DbError>(())
            })?;
        }
        Ok(())
    }

    // ── conflicts ────────────────────────────────────────────────────────────

    /// Cards with versions to choose from.
    pub fn conflicts(&self) -> SyncResult<Vec<Conflict>> {
        session::run(&self.db, |s| {
            let mut out = Vec::new();
            for card in s.tx.conflicted_cards()? {
                let Some(state) = s.card_state(&card)? else {
                    continue;
                };
                let mut others: Vec<OtherVersion> = state
                    .conflicts()
                    .filter_map(|v| {
                        Some(OtherVersion {
                            id: v.dot,
                            at: v.at.ms,
                            body: v.text.clone()?,
                        })
                    })
                    .collect();
                others.sort_by_key(|v| std::cmp::Reverse((v.at, v.id)));
                out.push(Conflict { card, others });
            }
            Ok(out)
        })
    }

    /// Decide about the versions of a card.
    pub fn resolve(&self, card: &str, resolution: Resolution) -> SyncResult<()> {
        session::run(&self.db, |s| {
            let state = s.card_state(card)?.ok_or(SyncError::NoSuchVersion)?;
            let shown = state.shown_index().ok_or(SyncError::NoSuchVersion)?;
            let chosen = match resolution {
                Resolution::KeepBoth => return Self::keep_both(s, card, state),
                Resolution::Keep => shown,
                Resolution::Use(dot) => state
                    .versions
                    .iter()
                    .position(|v| v.dot == dot)
                    .ok_or(SyncError::NoSuchVersion)?,
            };
            s.choose(card, state, chosen)
        })
    }

    /// Make a card of each version that is not shown.
    fn keep_both(s: &mut Session<'_, '_>, card: &str, state: CardState) -> SyncResult<()> {
        let shown = state.shown_index().ok_or(SyncError::NoSuchVersion)?;
        let others: Vec<_> = state.conflicts().cloned().collect();
        for version in others {
            let body = version.text.ok_or(SyncError::NoSuchVersion)?;
            if body.is_encrypted() {
                return Err(SyncError::Locked);
            }
            Self::copy_card(s, card, body, &version.blobs)?;
        }
        s.choose(card, state, shown)?;
        // The copies are new cards.
        s.capture()
    }

    fn copy_card(
        s: &mut Session<'_, '_>,
        card: &str,
        body: Body,
        blobs: &BTreeSet<String>,
    ) -> SyncResult<()> {
        let row = s.tx.card(s.user, card)?.ok_or(SyncError::NoSuchVersion)?;
        let now = notechest_core::now_millis();
        let copy = SyncCard {
            id: notechest_core::CardId::new().to_string(),
            title: body.title,
            content: body.content,
            plain_text: body.plain_text,
            lock_mode: body.lock_mode,
            encrypted: None,
            owner_key: None,
            is_pinned: false,
            is_favorite: false,
            sort_key: order::key_between(Some(&row.sort_key), None),
            created_at: now,
            updated_at: now,
            deleted_at: None,
            tags: row.tags,
            blobs: blobs.iter().cloned().collect(),
        };
        s.tx.write_card(s.user, &copy)?;
        Ok(())
    }
}

fn published_key(store_id: &str, device: &str) -> String {
    format!("published/{device}/{store_id}")
}

/// Own objects that are the latest with some entity, with those entities.
fn live_objects(
    tx: &mut SyncTx<'_>,
    store_id: &str,
) -> SyncResult<BTreeMap<String, Vec<(String, String)>>> {
    let mut live: BTreeMap<String, Vec<_>> = BTreeMap::new();
    for (object, item) in tx.live_items(store_id)? {
        live.entry(object).or_default().push(item);
    }
    Ok(live)
}

#[cfg(test)]
mod tests {
    use notechest_core::{Actor, LockMode, NewCard};

    use super::*;
    use crate::FolderStore;

    #[test]
    fn a_newer_format_asks_to_update_and_keeps_the_file() {
        let folder = tempfile::tempdir().unwrap();
        let store = FolderStore::new(folder.path());
        let db = Database::open_in_memory().unwrap();
        let user = db.create_user("me", "Me", None, true).unwrap().id;
        let phrase = RecoveryPhrase::generate().unwrap();
        let engine = Engine::create(&db, user, "s", &store, &phrase).unwrap();
        let name = ObjectName::new(&"0".repeat(32), 1);
        let path = format!("{CHANGES}/{name}");
        let file = engine.vault.seal_from_the_future(&path).unwrap();
        store.put(&path, &file).unwrap();
        for _ in 0..2 {
            let round = engine.sync("s", &store);
            assert!(matches!(round, Err(SyncError::NewerFormat)));
        }
        assert_eq!(store.get(&path).unwrap(), Some(file));
    }

    /// A round cut after recording an object and before knowing it arrived.
    #[test]
    fn an_interrupted_upload_is_repeated() {
        let folder = tempfile::tempdir().unwrap();
        let store = FolderStore::new(folder.path());
        let db = Database::open_in_memory().unwrap();
        let user = db.create_user("me", "Me", None, true).unwrap().id;
        let phrase = RecoveryPhrase::generate().unwrap();
        let engine = Engine::create(&db, user, "s", &store, &phrase).unwrap();
        db.create_card(
            &Actor::user(user),
            NewCard {
                title: "x".into(),
                content: "{}".into(),
                plain_text: String::new(),
                lock_mode: LockMode::None,
            },
        )
        .unwrap();
        let (name, batch, _) = engine.next_batch("s").unwrap().unwrap();
        let path = format!("{CHANGES}/{name}");
        let content = serde_json::to_vec(&batch).unwrap();
        let file = engine.vault.seal(&path, &content).unwrap();
        store.put(&path, &file).unwrap();
        let report = engine.sync("s", &store).unwrap();
        assert_eq!((report.sent, report.was_cloned), (1, false));
        assert_eq!(store.list(CHANGES).unwrap().len(), 1);
        assert_eq!(store.get(&path).unwrap(), None);
    }
}
