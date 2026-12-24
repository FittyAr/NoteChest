//! Devices that talk to each other directly, without a store in between.
//!
//! One device calls and the other answers. What they exchange is what goes into a store
//! (states of whole entities, attachments), sealed with the vault key as well, whatever the
//! connection does. How messages travel is not known here: see [`Link`].
//!
//! ```text
//! Hello   who I am, the devices I know        -> the same, and the last batch I got from you
//! Begin   the last batch I got from you       -> ready
//! Push    a batch                             -> done
//! Pull    I kept the previous one, next?      -> a batch, or nothing
//! Wanted                                      -> attachments you miss
//! Blob    an attachment                       -> its content
//! ```
//!
//! For the queues of the engine a peer is a store called `peer-<id>`. Nothing lists what a
//! peer has, so both sides remember the last batch that was delivered ([`Token`]). When they
//! disagree, one of the databases went back in time, and everything is sent again.

use std::collections::{BTreeMap, HashMap};
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use notechest_core::{CardId, Millis, UserId, now_millis};
use notechest_crypto::{RecoveryPhrase, VaultKey};
use notechest_db::Database;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::clock::{Clock, DeviceId};
use crate::engine::{BATCH_BYTES, BATCH_ENTITIES, Engine, Report};
use crate::error::{SyncError, SyncResult};
use crate::session::{self, CLOCK, RECOVERY, Session, load};
use crate::store::Store;
use crate::vault::{Entity, Vault};

/// `sync_meta` keys.
const ME: &str = "me";
const MEMBERS: &str = "members";
const REACHES: &str = "reaches";
/// Folder of a store with where devices can be reached.
const DEVICES: &str = "devices";
/// Prefix of the store names of peers.
const PEER: &str = "peer-";

/// What messages are sealed as, so that one cannot be passed off as another.
const ASK: &str = "peer/ask";
const ANSWER: &str = "peer/answer";
/// What the secret of the network identity is sealed as.
const IDENTITY: &str = "peer/identity";
const PASSWORD: &str = "local/password";
/// First byte of a request.
const PLAIN: u8 = 0;
const BLOB: u8 = 1;
/// Length of an attachment id (hex).
const BLOB_ID: usize = 64;

/// Times a round starts again because one side became another device.
const TRIES: usize = 5;
/// Without news for this long, the device that was calling is gone.
const PATIENCE: Duration = Duration::from_secs(30);

/// Takes a request to a peer and brings its answer.
pub trait Link: Send + Sync {
    /// Ask and wait for the answer.
    fn ask(&self, request: &[u8]) -> io::Result<Vec<u8>>;
}

/// Another device of the vault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    /// Its network identity.
    pub id: String,
    /// The name its user gave it.
    pub name: String,
}

/// What to reply to a request.
#[derive(Clone, Debug)]
pub struct Answer {
    /// The message.
    pub reply: Vec<u8>,
    /// The request brought changes to this collection.
    pub changed: bool,
}

/// A device in the list all of them share. The latest entry wins.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct Member {
    at: Millis,
    gone: bool,
    name: String,
}

type Members = BTreeMap<String, Member>;

/// Identifies a batch delivered to a peer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Token {
    seq: u64,
    id: Uuid,
}

/// Where the conversation with a peer is.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
struct Progress {
    /// The last batch it confirmed.
    sent: Option<Token>,
    /// One it may have kept, although its confirmation did not arrive.
    pending: Option<Token>,
    /// The highest number given to a batch. Never reused: two copies of the peer may hold
    /// different ones.
    issued: u64,
    /// The device's change counter when this was written. A copy of the database that goes
    /// on from here shares the changes up to it.
    counter: u64,
    /// This device lost changes: the peer has to send everything.
    ask_all: bool,
}

/// `(kind, id, generation)` in a batch.
type Items = Vec<(String, String, i64)>;

/// What is going on with a peer now.
#[derive(Debug, Default)]
struct Talk {
    calling: bool,
    answered: Option<Instant>,
    /// The batch it was given and has not confirmed.
    given: Option<(Token, Items)>,
}

/// Conversations of an engine.
#[derive(Clone, Debug)]
pub(crate) struct Talks {
    now: Arc<Mutex<HashMap<String, Talk>>>,
    patience: Duration,
}

impl Default for Talks {
    fn default() -> Self {
        Self {
            now: Arc::default(),
            patience: PATIENCE,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct PeerBatch {
    device: DeviceId,
    token: Token,
    entities: Vec<Entity>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "snake_case")]
enum Request {
    Hello {
        device: DeviceId,
        members: Members,
        #[serde(default)]
        reaches: Reaches,
    },
    Begin {
        device: DeviceId,
        got: Option<Token>,
        ask_all: bool,
    },
    Push(PeerBatch),
    Pull {
        device: DeviceId,
        kept: Option<Token>,
    },
    Wanted,
    Blob {
        id: String,
    },
    Bye,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "snake_case")]
enum Reply {
    Hello {
        device: DeviceId,
        members: Members,
        #[serde(default)]
        reaches: Reaches,
        got: Option<Token>,
    },
    Ready {
        ask_all: bool,
    },
    Batch(PeerBatch),
    Blobs {
        ids: Vec<String>,
    },
    Done,
    /// You use my identity: take another one.
    Renew,
    /// Something changed about who we are: start again.
    Again,
    /// I am calling you, or someone else is being served.
    Busy,
}

/// Where a device can be reached from outside of its local network. Only the other devices of
/// the vault get to know it.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Reach {
    /// When it said so; the newest counts.
    at: Millis,
    /// The relay where it waits for calls.
    pub relay: Option<String>,
    /// Its public addresses.
    pub addresses: Vec<SocketAddr>,
}

type Reaches = BTreeMap<String, Reach>;

/// What a device that links gets from one that is in the vault: the key, among others.
/// It must only travel to a device the user just approved.
#[derive(Serialize, Deserialize)]
pub struct Welcome {
    vault: Uuid,
    key: Zeroizing<String>,
    user: String,
    recovery: Vec<u8>,
    members: Members,
    #[serde(default)]
    reaches: Reaches,
}

impl std::fmt::Debug for Welcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Welcome(..)")
    }
}

impl Welcome {
    /// The vault it opens.
    pub fn vault(&self) -> Uuid {
        self.vault
    }
}

/// The name a peer has among the stores.
pub(crate) fn store_of(peer: &str) -> String {
    format!("{PEER}{peer}")
}

/// Whether a store is a peer, which only keeps what its own cards use.
pub(crate) fn is_peer(store: &str) -> bool {
    store.starts_with(PEER)
}

fn progress_key(store: &str) -> String {
    format!("progress/{store}")
}

fn got_key(device: DeviceId) -> String {
    format!("got/{}", device.0.simple())
}

fn merge_members(mine: &mut Members, theirs: Members) {
    for (id, member) in theirs {
        let known = mine.entry(id).or_insert_with(|| member.clone());
        if member > *known {
            *known = member;
        }
    }
}

impl Session<'_, '_> {
    fn members(&mut self) -> SyncResult<Members> {
        Ok(load(self.tx, MEMBERS)?.unwrap_or_default())
    }

    fn reaches(&mut self) -> SyncResult<Reaches> {
        Ok(load(self.tx, REACHES)?.unwrap_or_default())
    }

    /// Take the newest of each device in the vault, and forget the others.
    fn merge_reaches(&mut self, theirs: Reaches) -> SyncResult<()> {
        let members = self.members()?;
        let before = self.reaches()?;
        let mut all = before.clone();
        for (id, reach) in theirs {
            let mine = all.entry(id).or_default();
            if reach > *mine {
                *mine = reach;
            }
        }
        all.retain(|id, _| members.get(id).is_some_and(|m| !m.gone));
        if all != before {
            self.tx.set_meta(REACHES, &serde_json::to_string(&all)?)?;
        }
        Ok(())
    }

    /// Store the list, and keep a queue for each device in it.
    fn set_members(&mut self, members: &Members) -> SyncResult<()> {
        let me = self.tx.meta(ME)?;
        let list = serde_json::to_string(members)?;
        if self.tx.meta(MEMBERS)?.as_ref() == Some(&list) {
            return Ok(());
        }
        self.tx.set_meta(MEMBERS, &list)?;
        for (id, member) in members {
            let store = store_of(id);
            if member.gone || Some(id) == me.as_ref() {
                if self.stores.remove(&store) {
                    self.tx.forget_store(&store)?;
                    self.tx.delete_meta(&progress_key(&store))?;
                }
            } else if self.stores.insert(store.clone()) {
                self.tx.queue_all(&store)?;
            }
        }
        self.save_stores()?;
        // Forget where those that left can be reached.
        self.merge_reaches(Reaches::new())
    }

    fn progress(&mut self, store: &str) -> SyncResult<Progress> {
        Ok(load(self.tx, &progress_key(store))?.unwrap_or_default())
    }

    fn set_progress(&mut self, store: &str, mut progress: Progress) -> SyncResult<()> {
        progress.counter = self.clock.counter;
        let json = serde_json::to_string(&progress)?;
        Ok(self.tx.set_meta(&progress_key(store), &json)?)
    }

    /// After becoming another device: what this one had said and heard does not count.
    pub(crate) fn restart_peers(&mut self) -> SyncResult<()> {
        for store in self.stores.clone() {
            if is_peer(&store) {
                let progress = Progress {
                    ask_all: true,
                    ..Progress::default()
                };
                self.set_progress(&store, progress)?;
            }
        }
        Ok(())
    }

    /// Compare what a peer last got from this device with what this one sent. Returns the
    /// number of the last change both know if this database is the one that went back.
    fn check_progress(&mut self, store: &str, got: Option<Token>) -> SyncResult<Option<u64>> {
        let now = self.progress(store)?;
        if got == now.sent {
            return Ok(None);
        }
        if got.is_some() && got == now.pending {
            // It arrived after all. Its items are still queued, and go once more.
            let progress = Progress {
                sent: got,
                pending: None,
                ..now
            };
            self.set_progress(store, progress)?;
            return Ok(None);
        }
        if now.issued > 0 && got.is_some_and(|t| t.seq > now.issued) {
            return Ok(Some(now.counter));
        }
        // The peer went back, or was linked again.
        let progress = Progress {
            sent: got,
            pending: None,
            issued: now.issued.max(got.map_or(0, |t| t.seq)),
            ..now
        };
        self.set_progress(store, progress)?;
        self.tx.queue_all(store)?;
        Ok(None)
    }

    /// Merge a batch and remember that it was. `None` if it shows that a copy of this
    /// database uses the identity of this device.
    fn take_batch(&mut self, store: &str, batch: PeerBatch) -> SyncResult<Option<()>> {
        if batch.device == self.clock.device || self.is_impersonated(&batch.entities)? {
            return Ok(None);
        }
        self.merge(batch.entities, store)?;
        let token = serde_json::to_string(&batch.token)?;
        self.tx.set_meta(&got_key(batch.device), &token)?;
        Ok(Some(()))
    }
}

/// The caller's side of [`Talk`]; hangs up when dropped.
struct Call<'a> {
    engine: &'a Engine,
    peer: &'a str,
}

impl Drop for Call<'_> {
    fn drop(&mut self) {
        if let Some(talk) = self.engine.talks.now.lock().get_mut(self.peer) {
            talk.calling = false;
        }
    }
}

impl Engine {
    /// Start a vault with the cards of `user` and no store: only devices linked to this one
    /// will have a copy.
    pub fn start(db: &Database, user: UserId, phrase: &RecoveryPhrase) -> SyncResult<Self> {
        if Self::info(db)?.is_some() {
            return Err(SyncError::AlreadySetUp);
        }
        let vault = Vault {
            id: Uuid::now_v7(),
            key: VaultKey::generate()?,
        };
        let recovery = vault.seal_recovery(phrase, user)?;
        Self::set_up(db, vault, user, None, &recovery, |tx| {
            Ok(tx.mark_all_dirty(user)?)
        })
    }

    /// Whether [`Self::join_peer`] would find an empty collection. Ask before linking: the
    /// other device counts this one in once it hands the key over.
    pub fn can_join(db: &Database, user: UserId, disposable: &[CardId]) -> SyncResult<bool> {
        let (cards, tags) = db.sync_tx(|tx| tx.owned_ids(user))?;
        let empty = tags.is_empty()
            && cards
                .iter()
                .all(|id| disposable.iter().any(|d| d.to_string() == *id));
        Ok(empty)
    }

    /// Join a vault with what a device in it handed over. See [`Self::join`].
    pub fn join_peer(
        db: &Database,
        user: UserId,
        welcome: &Welcome,
        disposable: &[CardId],
    ) -> SyncResult<Self> {
        if Self::info(db)?.is_some() {
            return Err(SyncError::AlreadySetUp);
        }
        let owner = welcome.user.parse().map_err(|_| {
            SyncError::Crypto(notechest_crypto::CryptoError::Malformed("user id".into()))
        })?;
        let vault = Vault {
            id: welcome.vault,
            key: VaultKey::from_base64(&welcome.key)?,
        };
        let engine = Self::set_up(db, vault, owner, None, &welcome.recovery, |tx| {
            Self::adopt(tx, user, owner, disposable)
        })?;
        engine.meet(welcome)?;
        Ok(engine)
    }

    /// Learn the devices of a vault this one is already in.
    pub fn meet(&self, welcome: &Welcome) -> SyncResult<()> {
        if welcome.vault != self.vault.id {
            return Err(SyncError::OtherVault);
        }
        self.learn(welcome.members.clone(), welcome.reaches.clone())
    }

    /// What `peer` needs to join. Add it with [`Self::add_peer`] first.
    pub fn welcome(&self) -> SyncResult<Welcome> {
        let info = Self::info(&self.db)?.ok_or(SyncError::NotSetUp)?;
        session::run(&self.db, |s| {
            Ok(Welcome {
                vault: self.vault.id,
                key: self.vault.key.to_base64(),
                user: info.user.to_string(),
                recovery: load(s.tx, RECOVERY)?.ok_or(SyncError::NotSetUp)?,
                members: s.members()?,
                reaches: s.reaches()?,
            })
        })
    }

    /// Seal the secret of this device's network identity, to keep it in a file: only who has
    /// the vault key can use it.
    pub fn seal_identity(&self, secret: &[u8; 32]) -> SyncResult<Vec<u8>> {
        self.vault.seal(IDENTITY, secret)
    }

    /// Open what [`Self::seal_identity`] returned.
    pub fn open_identity(&self, sealed: &[u8]) -> SyncResult<Zeroizing<[u8; 32]>> {
        let content = self.vault.open(IDENTITY, sealed)?;
        let mut secret = Zeroizing::new([0; 32]);
        if content.len() != secret.len() {
            return Err(notechest_crypto::CryptoError::Malformed("identity".into()).into());
        }
        secret.copy_from_slice(&content);
        Ok(secret)
    }

    /// Seal a password of this computer (e.g. of a server), to keep it in a file like
    /// [`Self::seal_identity`].
    pub fn seal_password(&self, password: &str) -> SyncResult<Vec<u8>> {
        self.vault.seal(PASSWORD, password.as_bytes())
    }

    /// Open what [`Self::seal_password`] returned.
    pub fn open_password(&self, sealed: &[u8]) -> SyncResult<Zeroizing<String>> {
        let content = self.vault.open(PASSWORD, sealed)?;
        let text = std::str::from_utf8(&content)
            .map_err(|_| notechest_crypto::CryptoError::Malformed("password".into()))?;
        Ok(Zeroizing::new(text.to_owned()))
    }

    /// Say which device this is: its network identity and its name. A database that comes
    /// from another device (its identity was different) becomes a device of its own.
    pub fn introduce(&self, id: &str, name: &str) -> SyncResult<()> {
        let before = self.db.sync_tx(|tx| tx.meta(ME))?;
        if before.as_deref() == Some(id) {
            let same = session::run(&self.db, |s| {
                Ok(s.members()?.get(id).is_some_and(|m| m.name == name))
            })?;
            if same {
                return Ok(());
            }
        } else if before.is_some() {
            self.is_a_copy()?;
        }
        session::run(&self.db, |s| {
            s.tx.set_meta(ME, id)?;
            let mut members = s.members()?;
            let known = members.get(id);
            let member = Member {
                at: now_millis().max(known.map_or(0, |m| m.at + 1)),
                // Only linking again brings back a device that was removed.
                gone: known.is_some_and(|m| m.gone),
                name: name.to_owned(),
            };
            members.insert(id.to_owned(), member);
            s.set_members(&members)
        })
    }

    /// This database was copied or restored and another device may go on with the original:
    /// from now on, changes are made under a new identity.
    pub fn is_a_copy(&self) -> SyncResult<()> {
        let _round = self.round.lock();
        // Read before the session captures anything: the original captures on its own what
        // was pending when the copy was made.
        let clock: Clock = self
            .db
            .sync_tx(|tx| load(tx, CLOCK))?
            .ok_or(SyncError::NotSetUp)?;
        session::run(&self.db, |s| s.renew_identity(clock.counter))
    }

    /// The other devices.
    pub fn peers(&self) -> SyncResult<Vec<Peer>> {
        self.db.sync_tx(|tx| {
            let me = tx.meta(ME)?;
            let members: Members = load(tx, MEMBERS)?.unwrap_or_default();
            Ok(members
                .into_iter()
                .filter(|(id, m)| !m.gone && Some(id) != me.as_ref())
                .map(|(id, m)| Peer { id, name: m.name })
                .collect())
        })
    }

    /// Say where this device can be reached from outside, or with `None` that it cannot.
    /// The others hear of it the next time they sync, in whatever way. Returns whether it is
    /// news.
    pub fn set_reach(&self, relay: Option<String>, addresses: Vec<SocketAddr>) -> SyncResult<bool> {
        session::run(&self.db, |s| {
            let Some(me) = s.tx.meta(ME)? else {
                return Ok(false);
            };
            let mut reaches = s.reaches()?;
            let known = reaches.get(&me).cloned().unwrap_or_default();
            if known.relay == relay && known.addresses == addresses {
                return Ok(false);
            }
            let reach = Reach {
                at: now_millis().max(known.at + 1),
                relay,
                addresses,
            };
            reaches.insert(me, reach);
            s.tx.set_meta(REACHES, &serde_json::to_string(&reaches)?)?;
            Ok(true)
        })
    }

    /// Where a device said it can be reached.
    pub fn reach_of(&self, id: &str) -> SyncResult<Option<Reach>> {
        self.db
            .sync_tx(|tx| Ok(load::<Reaches>(tx, REACHES)?.and_then(|all| all.get(id).cloned())))
    }

    /// Exchange where devices can be reached through a store. Its files are called after the
    /// device and the moment, so that listing them is enough to know if there is news.
    pub(crate) fn exchange_reaches(&self, store: &dyn Store) -> SyncResult<()> {
        let (me, members, reaches) = session::run(&self.db, |s| {
            Ok((s.tx.meta(ME)?, s.members()?, s.reaches()?))
        })?;
        // Sync without direct connections does not need any of this.
        if me.is_none() || members.is_empty() {
            return Ok(());
        }
        let names: BTreeMap<String, &String> = members
            .iter()
            .filter(|(_, member)| !member.gone)
            .map(|(id, _)| (self.vault.key.name(&format!("reach/{id}")), id))
            .collect();
        let mut there = false;
        let mut old = Vec::new();
        let mut news = Reaches::new();
        for file in store.list(DEVICES)? {
            let Some((id, at)) = file.split_once('-').and_then(|(name, at)| {
                Some((*names.get(name)?, Millis::from_str_radix(at, 16).ok()?))
            }) else {
                continue;
            };
            let path = format!("{DEVICES}/{file}");
            let known = reaches.get(id).map_or(0, |r| r.at);
            if me.as_ref() == Some(id) && at <= known {
                // Each device only deletes what is its own.
                if at == known {
                    there = true;
                } else {
                    old.push(path);
                }
            } else if at > known.max(news.get(id).map_or(0, |r: &Reach| r.at))
                && let Some(content) = store.get(&path)?
            {
                // One that is still arriving is read the next time.
                let reach = self.vault.open(&path, &content).ok();
                if let Some(reach) = reach.and_then(|c| serde_json::from_slice(&c).ok()) {
                    news.insert(id.clone(), reach);
                }
            }
        }
        // Only its own: the others leave theirs, if they use this store.
        if let Some(me) = me
            && let Some(mine) = reaches.get(&me)
            && !there
        {
            let name = self.vault.key.name(&format!("reach/{me}"));
            let path = format!("{DEVICES}/{name}-{:x}", mine.at);
            store.put(&path, &self.vault.seal(&path, &serde_json::to_vec(mine)?)?)?;
        }
        for path in old {
            store.delete(&path)?;
        }
        if !news.is_empty() {
            session::run(&self.db, |s| s.merge_reaches(news))?;
        }
        Ok(())
    }

    /// Count a device in.
    pub fn add_peer(&self, id: &str, name: &str) -> SyncResult<()> {
        self.change_peer(id, Some(name))
    }

    /// Stop talking to a device, on every device as they hear of it. It keeps what it has.
    pub fn remove_peer(&self, id: &str) -> SyncResult<()> {
        self.change_peer(id, None)
    }

    fn change_peer(&self, id: &str, name: Option<&str>) -> SyncResult<()> {
        session::run(&self.db, |s| {
            let mut members = s.members()?;
            let known = members.get(id).cloned();
            let member = Member {
                at: now_millis().max(known.as_ref().map_or(0, |m| m.at + 1)),
                gone: name.is_none(),
                name: name.map_or_else(|| known.map_or_else(String::new, |m| m.name), Into::into),
            };
            members.insert(id.to_owned(), member);
            s.set_members(&members)
        })
    }

    fn learn(&self, theirs: Members, reaches: Reaches) -> SyncResult<()> {
        session::run(&self.db, |s| {
            let mut members = s.members()?;
            merge_members(&mut members, theirs);
            s.set_members(&members)?;
            s.merge_reaches(reaches)
        })
    }

    /// Whether something changed here that a peer does not have. Cheap.
    pub fn has_news_for(&self, peer: &str) -> SyncResult<bool> {
        self.has_news(&store_of(peer))
    }

    /// How long a device that stopped in the middle of a round is waited for (30 s).
    #[must_use]
    pub fn wait_for_peers(mut self, patience: Duration) -> Self {
        self.talks.patience = patience;
        self
    }

    // ── both sides ───────────────────────────────────────────────────────────

    fn device(&self) -> SyncResult<DeviceId> {
        let clock: Clock = self
            .db
            .sync_tx(|tx| load(tx, CLOCK))?
            .ok_or(SyncError::NotSetUp)?;
        Ok(clock.device)
    }

    fn renew(&self, last: u64) -> SyncResult<()> {
        tracing::info!("this collection went back in time, or was copied; using a new identity");
        let _round = self.round.lock();
        session::run(&self.db, |s| s.renew_identity(last))
    }

    fn seal_json<T: Serialize>(&self, path: &str, message: &T) -> SyncResult<Vec<u8>> {
        let json = Zeroizing::new(serde_json::to_vec(message)?);
        self.vault.seal(path, &json)
    }

    fn open_json<T: for<'a> Deserialize<'a>>(&self, path: &str, file: &[u8]) -> SyncResult<T> {
        Ok(serde_json::from_slice(&self.vault.open(path, file)?)?)
    }

    /// The next batch for a peer.
    fn batch_for(&self, store: &str) -> SyncResult<Option<(PeerBatch, Items)>> {
        session::run(&self.db, |s| {
            // Peers forget attachments by themselves.
            for id in s.tx.queued_drops(store, Millis::MAX)? {
                s.tx.unqueue_drop(store, &id)?;
            }
            let (entities, items) = s.queued_entities(store, BATCH_ENTITIES, BATCH_BYTES)?;
            if items.is_empty() {
                return Ok(None);
            }
            let progress = s.progress(store)?;
            let token = Token {
                seq: progress.issued + 1,
                id: Uuid::now_v7(),
            };
            let progress = Progress {
                pending: Some(token),
                issued: token.seq,
                ..progress
            };
            s.set_progress(store, progress)?;
            let batch = PeerBatch {
                device: s.clock.device,
                token,
                entities,
            };
            Ok(Some((batch, items)))
        })
    }

    /// A peer has a batch.
    fn delivered(&self, store: &str, token: Token, items: &Items) -> SyncResult<()> {
        session::run(&self.db, |s| {
            let progress = s.progress(store)?;
            if progress.pending != Some(token) {
                return Ok(());
            }
            let progress = Progress {
                sent: Some(token),
                pending: None,
                ..progress
            };
            s.set_progress(store, progress)?;
            for (kind, id, generation) in items {
                s.tx.unqueue(store, kind, id, *generation)?;
            }
            Ok(())
        })
    }

    /// Returns `false` if this device had to take another identity.
    fn take(&self, store: &str, batch: PeerBatch) -> SyncResult<bool> {
        let taken = session::run(&self.db, |s| s.take_batch(store, batch))?;
        if taken.is_none() {
            self.renew(0)?;
        }
        Ok(taken.is_some())
    }

    /// Returns `false` if this device had to take another identity.
    fn agree(&self, store: &str, got: Option<Token>, send_all: bool) -> SyncResult<bool> {
        let last = session::run(&self.db, |s| {
            if send_all {
                s.tx.queue_all(store)?;
            }
            s.check_progress(store, got)
        })?;
        if let Some(last) = last {
            self.renew(last)?;
        }
        Ok(last.is_none())
    }

    fn asked_all(&self, store: &str) -> SyncResult<()> {
        session::run(&self.db, |s| {
            let progress = s.progress(store)?;
            if progress.ask_all {
                let progress = Progress {
                    ask_all: false,
                    ..progress
                };
                s.set_progress(store, progress)?;
            }
            Ok(())
        })
    }

    /// `None` if it is not here, or belongs to another user of this database.
    fn blob_for_peer(&self, id: &str) -> SyncResult<Option<Vec<u8>>> {
        let blob = session::run(&self.db, |s| {
            if !s.tx.owned_blobs(s.user)?.iter().any(|b| b == id) {
                return Ok(None);
            }
            Ok(s.tx.blob(id)?)
        })?;
        blob.map(|b| self.vault.seal_blob(&self.vault.blob_path(id), &b))
            .transpose()
    }

    fn take_blob(&self, id: &str, file: &[u8]) -> SyncResult<()> {
        let blob = self.vault.open_blob(&self.vault.blob_path(id), file)?;
        session::run(&self.db, |s| {
            if s.tx.wanted_blobs()?.iter().any(|b| b == id) {
                s.tx.receive_blob(id, &blob)?;
            }
            Ok(())
        })
    }

    // ── calling ──────────────────────────────────────────────────────────────

    /// Exchange changes with a peer. It can be interrupted at any point: the next round
    /// continues.
    pub fn sync_peer(&self, peer: &str, link: &dyn Link) -> SyncResult<Report> {
        let _call = {
            let mut talks = self.talks.now.lock();
            let talk = talks.entry(peer.to_owned()).or_default();
            let answering = talk
                .answered
                .is_some_and(|at| at.elapsed() < self.talks.patience);
            if talk.calling || answering {
                return Err(SyncError::Busy);
            }
            talk.calling = true;
            Call { engine: self, peer }
        };
        let mut report = Report::default();
        let restoring = self.start_restoring()?;
        self.call(peer, link, &mut report)?;
        if restoring {
            self.finish_restoring()?;
            self.call(peer, link, &mut report)?;
        }
        // So that it can call at once. If it does not hear, it waits.
        let _ = self.ask(link, &Request::Bye);
        (report.conflicts, report.missing_attachments) = session::run(&self.db, |s| {
            Ok((s.tx.conflicted_cards()?.len(), s.tx.wanted_blobs()?.len()))
        })?;
        Ok(report)
    }

    fn call(&self, peer: &str, link: &dyn Link, report: &mut Report) -> SyncResult<()> {
        for _ in 0..TRIES {
            if self.try_call(peer, link, report)? {
                return Ok(());
            }
            report.was_cloned = true;
        }
        Err(SyncError::Busy)
    }

    fn ask(&self, link: &dyn Link, request: &Request) -> SyncResult<Reply> {
        let mut message = vec![PLAIN];
        message.extend(self.seal_json(ASK, request)?);
        self.open_json(ANSWER, &link.ask(&message)?)
    }

    /// Returns `false` if it has to be repeated: one side has a new identity.
    fn try_call(&self, peer: &str, link: &dyn Link, report: &mut Report) -> SyncResult<bool> {
        let store = store_of(peer);
        let device = self.device()?;
        let (members, reaches) = session::run(&self.db, |s| {
            if !s.stores.contains(&store) {
                return Err(SyncError::NotLinked);
            }
            Ok((s.members()?, s.reaches()?))
        })?;
        let hello = Request::Hello {
            device,
            members,
            reaches,
        };
        let (theirs, got) = match self.ask(link, &hello)? {
            Reply::Hello {
                device,
                members,
                reaches,
                got,
            } => {
                self.learn(members, reaches)?;
                (device, got)
            }
            Reply::Renew => {
                self.renew(0)?;
                return Ok(false);
            }
            other => return other.unexpected(),
        };
        if !self.agree(&store, got, false)? {
            return Ok(false);
        }
        let (got, ask_all) = session::run(&self.db, |s| {
            Ok((load(s.tx, &got_key(theirs))?, s.progress(&store)?.ask_all))
        })?;
        let begin = Request::Begin {
            device,
            got,
            ask_all,
        };
        match self.ask(link, &begin)? {
            Reply::Ready { ask_all } => {
                self.asked_all(&store)?;
                if ask_all {
                    self.db.sync_tx(|tx| tx.queue_all(&store))?;
                }
            }
            other => return other.unexpected(),
        }
        if !self.push(&store, link, report)? {
            return Ok(false);
        }
        let mut kept = None;
        loop {
            match self.ask(link, &Request::Pull { device, kept })? {
                Reply::Batch(batch) => {
                    let token = batch.token;
                    if !self.take(&store, batch)? {
                        return Ok(false);
                    }
                    kept = Some(token);
                    report.received += 1;
                }
                Reply::Done => break,
                other => return other.unexpected(),
            }
        }
        for id in self.db.sync_tx(|tx| tx.wanted_blobs())? {
            let mut message = vec![PLAIN];
            message.extend(self.seal_json(ASK, &Request::Blob { id: id.clone() })?);
            let file = link.ask(&message)?;
            if !file.is_empty() {
                self.take_blob(&id, &file)?;
            }
        }
        if let Reply::Blobs { ids } = self.ask(link, &Request::Wanted)? {
            for id in ids.iter().filter(|id| id.len() == BLOB_ID) {
                if let Some(file) = self.blob_for_peer(id)? {
                    let message = [&[BLOB], id.as_bytes(), &file].concat();
                    link.ask(&message)?;
                }
            }
        }
        // Merging may have produced something new, such as a sealed version.
        self.push(&store, link, report)
    }

    fn push(&self, store: &str, link: &dyn Link, report: &mut Report) -> SyncResult<bool> {
        while let Some((batch, items)) = self.batch_for(store)? {
            let token = batch.token;
            match self.ask(link, &Request::Push(batch))? {
                Reply::Done => self.delivered(store, token, &items)?,
                other => return other.unexpected(),
            }
            report.sent += 1;
        }
        Ok(true)
    }

    // ── answering ────────────────────────────────────────────────────────────

    /// Answer a request of `peer`, whose identity the connection has verified.
    pub fn answer(&self, peer: &str, request: &[u8]) -> SyncResult<Answer> {
        let store = store_of(peer);
        let me = session::run(&self.db, |s| {
            if !s.stores.contains(&store) {
                return Err(SyncError::NotLinked);
            }
            Ok(s.tx.meta(ME)?.unwrap_or_default())
        })?;
        let blob = match request.split_first() {
            Some((&PLAIN, rest)) => Err(self.open_json::<Request>(ASK, rest)?),
            Some((&BLOB, rest)) if rest.len() > BLOB_ID => Ok(rest.split_at(BLOB_ID)),
            _ => return Err(SyncError::NotLinked),
        };
        {
            let mut talks = self.talks.now.lock();
            let talk = talks.entry(peer.to_owned()).or_default();
            // Both called at once: one of the calls has to give way.
            if talk.calling && me.as_str() < peer {
                return self.reply(&Reply::Busy, false);
            }
            talk.answered = Some(Instant::now());
        }
        let request = match blob {
            Err(request) => request,
            Ok((id, file)) => {
                let id = std::str::from_utf8(id).map_err(|_| SyncError::NotLinked)?;
                self.take_blob(id, file)?;
                return self.reply(&Reply::Done, true);
            }
        };
        let mut changed = false;
        let reply = match request {
            Request::Hello {
                device,
                members,
                reaches,
            } => {
                // What a restored backup has is copied before anything arrives.
                self.start_restoring()?;
                self.learn(members, reaches)?;
                if device == self.device()? {
                    // The same one gives way, whoever calls.
                    if me.as_str() > peer {
                        return self.reply(&Reply::Renew, false);
                    }
                    self.renew(0)?;
                }
                session::run(&self.db, |s| {
                    Ok(Reply::Hello {
                        device: s.clock.device,
                        members: s.members()?,
                        reaches: s.reaches()?,
                        got: load(s.tx, &got_key(device))?,
                    })
                })?
            }
            Request::Begin {
                device,
                got,
                ask_all,
            } => {
                if device == self.device()? || !self.agree(&store, got, ask_all)? {
                    Reply::Again
                } else {
                    let ask_all = session::run(&self.db, |s| Ok(s.progress(&store)?.ask_all))?;
                    Reply::Ready { ask_all }
                }
            }
            Request::Push(batch) => {
                self.asked_all(&store)?;
                changed = true;
                if self.take(&store, batch)? {
                    Reply::Done
                } else {
                    Reply::Again
                }
            }
            Request::Pull { device, kept } => {
                self.asked_all(&store)?;
                if device == self.device()? {
                    return self.reply(&Reply::Again, false);
                }
                let given = self.given(peer, None);
                if let Some((token, items)) = given
                    && Some(token) == kept
                {
                    self.delivered(&store, token, &items)?;
                }
                match self.batch_for(&store)? {
                    Some((batch, items)) => {
                        self.given(peer, Some((batch.token, items)));
                        Reply::Batch(batch)
                    }
                    None => Reply::Done,
                }
            }
            Request::Wanted => Reply::Blobs {
                ids: self.db.sync_tx(|tx| tx.wanted_blobs())?,
            },
            Request::Blob { id } => {
                return Ok(Answer {
                    reply: self.blob_for_peer(&id)?.unwrap_or_default(),
                    changed: false,
                });
            }
            Request::Bye => {
                self.talks.now.lock().remove(peer);
                Reply::Done
            }
        };
        self.reply(&reply, changed)
    }

    fn given(&self, peer: &str, next: Option<(Token, Items)>) -> Option<(Token, Items)> {
        let mut talks = self.talks.now.lock();
        let talk = talks.entry(peer.to_owned()).or_default();
        std::mem::replace(&mut talk.given, next)
    }

    fn reply(&self, reply: &Reply, changed: bool) -> SyncResult<Answer> {
        Ok(Answer {
            reply: self.seal_json(ANSWER, reply)?,
            changed,
        })
    }
}

impl Reply {
    fn unexpected(self) -> SyncResult<bool> {
        match self {
            Self::Again | Self::Renew => Ok(false),
            Self::Busy => Err(SyncError::Busy),
            _ => Err(io::Error::other("unexpected answer").into()),
        }
    }
}
