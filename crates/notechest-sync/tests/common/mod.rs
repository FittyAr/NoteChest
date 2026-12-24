//! A device as the app uses it, and a store that misbehaves.
#![allow(dead_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::sync::{Arc, LazyLock, Mutex};

use notechest_core::{Actor, CardId, EncryptedPayload, LockMode, NewCard, TagId, UserId};
use notechest_crypto::{CardKey, UserSecret};
use notechest_db::{ContentUpdate, CredentialUpdate, Database, SyncCard};
use notechest_sync::state::{Body, CardState};
use notechest_sync::{Engine, Link, Seen, Store};

/// Small deterministic generator (SplitMix64).
#[derive(Clone)]
pub struct Rng(pub u64);

impl Rng {
    pub fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        usize::try_from((z ^ (z >> 31)) % n as u64).unwrap()
    }

    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    pub fn pick<T: Clone>(&mut self, from: &[T]) -> Option<T> {
        (!from.is_empty()).then(|| from[self.below(from.len())].clone())
    }
}

struct Files {
    now: BTreeMap<String, Vec<u8>>,
    deleted: BTreeMap<String, Vec<u8>>,
    rng: Rng,
    /// Percentage of operations that go wrong.
    trouble: usize,
}

/// A store in memory: it fails before or after doing the work, hides files that just
/// arrived, brings deleted ones back and returns damaged content.
#[derive(Clone)]
pub struct Memory(Arc<Mutex<Files>>);

impl Memory {
    pub fn new(seed: u64) -> Self {
        Self(Arc::new(Mutex::new(Files {
            now: BTreeMap::new(),
            deleted: BTreeMap::new(),
            rng: Rng(seed),
            trouble: 0,
        })))
    }

    pub fn trouble(&self, percent: usize) {
        self.0.lock().unwrap().trouble = percent;
    }

    pub fn files(&self) -> BTreeMap<String, Vec<u8>> {
        self.0.lock().unwrap().now.clone()
    }

    pub fn set(&self, path: &str, data: Option<Vec<u8>>) {
        let mut files = self.0.lock().unwrap();
        match data {
            Some(data) => files.now.insert(path.into(), data),
            None => files.now.remove(path),
        };
    }
}

fn cut() -> io::Error {
    io::Error::other("connection lost")
}

impl Store for Memory {
    fn list(&self, folder: &str) -> io::Result<Vec<String>> {
        let mut files = self.0.lock().unwrap();
        let trouble = files.trouble;
        if files.rng.chance(trouble) {
            return Err(cut());
        }
        if files.rng.chance(trouble) {
            let gone: Vec<_> = files.deleted.keys().cloned().collect();
            if let Some(path) = files.rng.pick(&gone)
                && let Some(data) = files.deleted.remove(&path)
            {
                files.now.insert(path, data);
            }
        }
        let prefix = format!("{folder}/");
        let names: Vec<String> = files
            .now
            .keys()
            .filter_map(|p| p.strip_prefix(&prefix).map(str::to_owned))
            .collect();
        Ok(names
            .into_iter()
            .filter(|_| !files.rng.chance(trouble))
            .collect())
    }

    fn get(&self, path: &str) -> io::Result<Option<Vec<u8>>> {
        let mut files = self.0.lock().unwrap();
        let trouble = files.trouble;
        if files.rng.chance(trouble) {
            return Err(cut());
        }
        let mut data = files.now.get(path).cloned();
        if path.contains('/')
            && files.rng.chance(trouble)
            && let Some(data) = &mut data
        {
            let half = data.len() / 2;
            data.truncate(half);
        }
        Ok(data)
    }

    fn put(&self, path: &str, data: &[u8]) -> io::Result<()> {
        let mut files = self.0.lock().unwrap();
        let trouble = files.trouble;
        if files.rng.chance(trouble) {
            return Err(cut());
        }
        files.now.insert(path.into(), data.to_vec());
        if files.rng.chance(trouble) {
            return Err(cut());
        }
        Ok(())
    }

    fn delete(&self, path: &str) -> io::Result<()> {
        let mut files = self.0.lock().unwrap();
        let trouble = files.trouble;
        if files.rng.chance(trouble) {
            return Err(cut());
        }
        if let Some(data) = files.now.remove(path) {
            files.deleted.insert(path.into(), data);
        }
        Ok(())
    }
}

/// A connection to another device, that breaks before or after the request arrives.
pub struct Wire {
    from: String,
    to: Engine,
    rng: Mutex<Rng>,
    trouble: usize,
}

impl Wire {
    pub fn new(from: &str, to: &Engine, seed: u64, trouble: usize) -> Self {
        Self {
            from: from.into(),
            to: to.clone(),
            rng: Mutex::new(Rng(seed)),
            trouble,
        }
    }
}

impl Link for Wire {
    fn ask(&self, request: &[u8]) -> io::Result<Vec<u8>> {
        let mut rng = self.rng.lock().unwrap();
        if rng.chance(self.trouble) {
            return Err(cut());
        }
        let answer = self
            .to
            .answer(&self.from, request)
            .map_err(io::Error::other)?;
        if rng.chance(self.trouble) {
            return Err(cut());
        }
        Ok(answer.reply)
    }
}

/// The user, the same on every device. Deriving their keys is slow, so it is done once.
pub struct Owner {
    pub id: UserId,
    pub public: String,
    pub sealed: EncryptedPayload,
    pub secret: UserSecret,
}

pub static OWNER: LazyLock<Owner> = LazyLock::new(|| {
    let id = UserId::new();
    let (public, sealed, secret) =
        notechest_crypto::generate_user_keys("password", &id.to_string()).unwrap();
    Owner {
        id,
        public,
        sealed,
        secret,
    }
});

pub fn give_keys(db: &Database) {
    db.update_credentials(
        OWNER.id,
        &CredentialUpdate {
            lock_hash: Some(Some("hash".into())),
            keys: Some((OWNER.public.clone(), OWNER.sealed.clone())),
            ..CredentialUpdate::default()
        },
    )
    .unwrap();
}

/// A new collection whose user is [`OWNER`].
pub fn owner_db() -> Database {
    let (db, user) = empty_db();
    db.sync_tx::<_, notechest_db::DbError>(|tx| tx.adopt_user_id(user, OWNER.id))
        .unwrap();
    db
}

/// A new collection with some other user.
pub fn empty_db() -> (Database, UserId) {
    let db = Database::open_in_memory().unwrap();
    let user = db.create_user("me", "Me", None, true).unwrap().id;
    (db, user)
}

/// The operations of the app that matter here.
#[derive(Clone)]
pub struct Device {
    pub db: Database,
    pub engine: Engine,
}

fn me() -> Actor {
    Actor::user(OWNER.id)
}

fn doc(text: &str, blob: Option<&str>) -> String {
    serde_json::json!({ "text": text, "blob": blob }).to_string()
}

fn blobs_in(content: &str) -> Vec<String> {
    let doc: serde_json::Value = serde_json::from_str(content).unwrap();
    doc["blob"]
        .as_str()
        .map(str::to_owned)
        .into_iter()
        .collect()
}

impl Device {
    pub fn cards(&self) -> Vec<SyncCard> {
        self.db
            .sync_tx::<_, notechest_db::DbError>(|tx| {
                let mut out = Vec::new();
                for id in tx.entity_ids("card")? {
                    out.extend(tx.card(OWNER.id, &id)?);
                }
                Ok(out)
            })
            .unwrap()
    }

    pub fn card(&self, id: CardId) -> Option<SyncCard> {
        self.db
            .sync_tx::<_, notechest_db::DbError>(|tx| tx.card(OWNER.id, &id.to_string()))
            .unwrap()
    }

    pub fn titles(&self) -> Vec<String> {
        let mut titles: Vec<_> = self
            .cards()
            .into_iter()
            .filter(|c| c.deleted_at.is_none())
            .map(|c| c.title)
            .collect();
        titles.sort();
        titles
    }

    pub fn create(&self, title: &str) -> CardId {
        self.db
            .create_card(
                &me(),
                NewCard {
                    title: title.into(),
                    content: doc(title, None),
                    plain_text: title.into(),
                    lock_mode: LockMode::None,
                },
            )
            .unwrap()
            .id
    }

    /// The readable document of a card.
    pub fn read(&self, card: &SyncCard) -> String {
        match &card.encrypted {
            None => card.content.clone(),
            Some(payload) => {
                let key = notechest_crypto::unwrap_card_key(
                    card.owner_key.as_ref().unwrap(),
                    &OWNER.secret,
                    &card.id,
                )
                .unwrap();
                let payload = serde_json::from_str(payload).unwrap();
                notechest_crypto::decrypt_with_key(&payload, &key, card.id.as_bytes())
                    .unwrap()
                    .to_string()
            }
        }
    }

    pub fn edit(&self, id: CardId, title: &str, attachment: Option<&[u8]>) {
        let card = self.card(id).unwrap();
        let blob = attachment.map(|data| {
            self.db
                .put_blob(data, "image/png", Some("a.png"))
                .unwrap()
                .id
                .0
        });
        let content = doc(title, blob.as_deref());
        let mut update = ContentUpdate {
            title: title.into(),
            content: String::new(),
            plain_text: String::new(),
            encrypted: None,
            blob_ids: blob.into_iter().collect(),
        };
        if card.encrypted.is_some() {
            let key = notechest_crypto::unwrap_card_key(
                card.owner_key.as_ref().unwrap(),
                &OWNER.secret,
                &card.id,
            )
            .unwrap();
            update.encrypted = Some(
                notechest_crypto::encrypt_with_key(&content, &key, card.id.as_bytes()).unwrap(),
            );
        } else {
            update.content = content;
            update.plain_text = title.into();
        }
        self.db
            .update_card_content(&me(), id, update, 50, 0)
            .unwrap();
    }

    /// Save what was typed in an editor that was opened with `seen`.
    pub fn type_over(&self, id: CardId, seen: &Seen, title: &str) {
        let update = ContentUpdate {
            title: title.into(),
            content: doc(title, None),
            plain_text: title.into(),
            encrypted: None,
            blob_ids: Vec::new(),
        };
        self.engine
            .save_card(&me(), id, seen, update, 50, 0)
            .unwrap();
    }

    pub fn encrypt(&self, id: CardId) {
        let card = self.card(id).unwrap();
        let content = self.read(&card);
        let key = CardKey::generate().unwrap();
        let payload =
            notechest_crypto::encrypt_with_key(&content, &key, card.id.as_bytes()).unwrap();
        let wrapped = notechest_crypto::wrap_card_key(&key, &OWNER.public, &card.id).unwrap();
        self.db
            .set_card_lock(
                &me(),
                id,
                LockMode::Encrypted,
                "",
                "",
                Some(&payload),
                &[(OWNER.id, wrapped)],
                &blobs_in(&content),
            )
            .unwrap();
    }

    pub fn decrypt(&self, id: CardId) {
        let card = self.card(id).unwrap();
        let content = self.read(&card);
        let blobs = blobs_in(&content);
        self.db
            .set_card_lock(
                &me(),
                id,
                LockMode::None,
                &content,
                &card.title,
                None,
                &[],
                &blobs,
            )
            .unwrap();
    }

    pub fn trash(&self, id: CardId) {
        self.db.delete_card(&me(), id).unwrap();
    }

    pub fn restore(&self, id: CardId) {
        self.db.restore_card(&me(), id).unwrap();
    }

    pub fn purge(&self, id: CardId) {
        self.db.purge_card(&me(), id).unwrap();
    }

    pub fn pin(&self, id: CardId, on: bool) {
        self.db.set_card_pinned(&me(), id, on).unwrap();
    }

    pub fn tag(&self, name: &str) -> TagId {
        self.db.create_tag(OWNER.id, name, "#112233").unwrap().id
    }

    pub fn tags(&self) -> Vec<(TagId, String)> {
        self.db
            .list_tags(OWNER.id)
            .unwrap()
            .into_iter()
            .map(|t| (t.id, t.name))
            .collect()
    }

    pub fn set_tags(&self, id: CardId, tags: &[TagId]) {
        self.db.set_card_tags(&me(), id, tags).unwrap();
    }

    /// Everything the user can see, to compare devices.
    pub fn view(&self) -> BTreeMap<String, String> {
        let conflicts: BTreeMap<String, BTreeSet<String>> = self
            .engine
            .conflicts()
            .unwrap()
            .into_iter()
            .map(|c| {
                let bodies = c.others.iter().map(|o| o.body.hash()).collect();
                (c.card, bodies)
            })
            .collect();
        let mut out: BTreeMap<String, String> = self
            .cards()
            .into_iter()
            .map(|mut c| {
                // Local details: when a pin was made, and images of older versions.
                c.updated_at = 0;
                c.blobs.clear();
                let conflicts = conflicts.get(&c.id);
                (c.id.clone(), format!("{c:?} {conflicts:?}"))
            })
            .collect();
        for (id, name) in self.tags() {
            out.insert(id.to_string(), name);
        }
        out
    }

    /// Titles of every version the user can get to.
    pub fn reachable(&self) -> BTreeSet<String> {
        let conflicts = self.engine.conflicts().unwrap();
        let others = conflicts
            .into_iter()
            .flat_map(|c| c.others)
            .map(|o| o.body.title);
        self.cards()
            .into_iter()
            .map(|c| c.title)
            .chain(others)
            .collect()
    }

    /// Every card opens, with its attachment, and an encrypted one has no readable version.
    pub fn check_content(&self) {
        let cards = self.cards();
        for card in &cards {
            for blob in blobs_in(&self.read(card)) {
                assert!(
                    self.db.blob(&blob).unwrap().is_some(),
                    "attachment of {}",
                    card.title
                );
            }
        }
        for card in &cards {
            let state = self
                .db
                .sync_tx::<_, notechest_db::DbError>(|tx| tx.entity("card", &card.id))
                .unwrap()
                .unwrap()
                .0;
            let state: CardState = serde_json::from_str(&state).unwrap();
            if state.versions.iter().any(|v| v.encrypted) {
                let mut texts = state.versions.iter().filter_map(|v| v.text.as_ref());
                assert!(texts.all(Body::is_encrypted), "{}", card.title);
            }
        }
        for conflict in self.engine.conflicts().unwrap() {
            let shown = cards.iter().find(|c| c.id == conflict.card).unwrap();
            for other in conflict.others {
                let as_card = SyncCard {
                    content: other.body.content,
                    encrypted: other.body.encrypted,
                    owner_key: other.body.owner_key,
                    ..shown.clone()
                };
                self.read(&as_card);
            }
        }
    }
}
