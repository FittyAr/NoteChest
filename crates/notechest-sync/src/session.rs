//! One transaction of the engine: what the user changed goes into the mergeable states, and
//! what other devices changed goes into the cards.
//!
//! Every session starts by capturing local changes, so nothing coming from outside can
//! overwrite an edit that was not accounted for.

use std::collections::{BTreeMap, BTreeSet};

use notechest_core::{EncryptedPayload, LockMode, Millis, UserId};
use notechest_crypto::CardKey;
use notechest_db::{Database, SyncCard, SyncTag, SyncTx, SyncUserKeys};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::clock::{Clock, Context, DeviceId, Stamp};
use crate::peers::is_peer;
use crate::state::{Body, CardState, Keys, Latest, TagState, UserState, Version};
use crate::vault::Entity;
use crate::{SyncError, SyncResult};

pub(crate) const VAULT: &str = "vault";
pub(crate) const USER: &str = "user";
pub(crate) const STORES: &str = "stores";
pub(crate) const CLOCK: &str = "clock";
pub(crate) const RECOVERY: &str = "recovery";
pub(crate) const RETIRED: &str = "retired";

const CARD: &str = "card";
const TAG: &str = "tag";

/// What the engine last left in (or read from) a card's row. A difference with the row is a
/// change by the user.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct CardShadow {
    hash: String,
    trashed: Option<Millis>,
    tags: BTreeSet<String>,
    pinned: bool,
    favorite: bool,
    sort_key: String,
}

impl CardShadow {
    fn of(row: &SyncCard) -> Self {
        Self {
            hash: body_of(row).hash(),
            trashed: row.deleted_at,
            tags: row.tags.clone(),
            pinned: row.is_pinned,
            favorite: row.is_favorite,
            sort_key: row.sort_key.clone(),
        }
    }
}

/// The same for a tag.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct TagShadow {
    name: String,
    color: String,
    deleted: bool,
    /// The tag that stands for it (see [`Session::aliases`]).
    stands: Option<String>,
}

impl TagShadow {
    fn of(row: &SyncTag, stands: Option<String>) -> Self {
        Self {
            name: row.name.clone(),
            color: row.color.clone(),
            deleted: row.deleted,
            stands,
        }
    }
}

pub(crate) fn body_of(row: &SyncCard) -> Body {
    Body {
        title: row.title.clone(),
        content: row.content.clone(),
        plain_text: row.plain_text.clone(),
        lock_mode: row.lock_mode.clone(),
        encrypted: row.encrypted.clone(),
        owner_key: row.owner_key.clone(),
    }
}

fn keys_of(row: SyncUserKeys) -> Keys {
    Keys {
        lock_hash: row.lock_hash,
        public_key: row.public_key,
        secret_key: row.secret_key,
    }
}

/// The open transaction and what is needed along it.
pub(crate) struct Session<'a, 'b> {
    pub tx: &'a mut SyncTx<'b>,
    pub user: UserId,
    pub clock: Clock,
    pub stores: BTreeSet<String>,
    /// Tag -> the tag that stands for it, or `None` if it is deleted.
    aliases: Option<BTreeMap<String, Option<String>>>,
    /// Readable text was replaced by an encrypted form.
    hid_text: bool,
}

/// Run `f` in one transaction, after capturing what changed locally.
pub(crate) fn run<T>(
    db: &Database,
    f: impl FnOnce(&mut Session<'_, '_>) -> SyncResult<T>,
) -> SyncResult<T> {
    let (out, hid_text) = db.sync_tx(|tx| {
        let user = tx.meta(USER)?.ok_or(SyncError::NotSetUp)?;
        let user = user
            .parse()
            .map_err(|_| notechest_db::DbError::Corrupt("sync user".into()))?;
        let clock: Clock = load(tx, CLOCK)?.ok_or(SyncError::NotSetUp)?;
        let stores = load(tx, STORES)?.unwrap_or_default();
        let mut session = Session {
            tx,
            user,
            clock,
            stores,
            aliases: None,
            hid_text: false,
        };
        session.capture()?;
        let out = f(&mut session)?;
        // What is marked now was written by the engine itself.
        session.tx.clear_all_dirty()?;
        let clock = serde_json::to_string(&session.clock)?;
        session.tx.set_meta(CLOCK, &clock)?;
        Ok::<_, SyncError>((out, session.hid_text))
    })?;
    if hid_text && let Err(e) = db.sync_checkpoint() {
        // The encryption is committed; only the log keeps the old text a bit longer.
        tracing::warn!("WAL checkpoint after a synced encryption failed: {e}");
    }
    Ok(out)
}

/// Read a JSON value of the engine.
pub(crate) fn load<T: DeserializeOwned>(tx: &mut SyncTx<'_>, key: &str) -> SyncResult<Option<T>> {
    Ok(match tx.meta(key)? {
        Some(json) => Some(serde_json::from_str(&json)?),
        None => None,
    })
}

impl Session<'_, '_> {
    fn latest<T>(&mut self, value: T) -> Latest<T> {
        Latest {
            at: self.clock.stamp(),
            value,
        }
    }

    /// Queue an entity for every store except the one it came from.
    fn publish(&mut self, kind: &str, id: &str, except: Option<&str>) -> SyncResult<()> {
        for store in &self.stores {
            if Some(store.as_str()) != except {
                self.tx.queue(store, kind, id)?;
            }
        }
        Ok(())
    }

    fn state<S: DeserializeOwned, W: DeserializeOwned>(
        &mut self,
        kind: &str,
        id: &str,
    ) -> SyncResult<Option<(S, W)>> {
        Ok(match self.tx.entity(kind, id)? {
            Some((state, shadow)) => Some((
                serde_json::from_str(&state)?,
                serde_json::from_str(&shadow)?,
            )),
            None => None,
        })
    }

    // ── from the collection to the states ────────────────────────────────────

    /// Account for everything the user changed since the last session.
    pub fn capture(&mut self) -> SyncResult<()> {
        for (kind, id) in self.tx.dirty()? {
            match kind.as_str() {
                CARD => self.capture_card(&id)?,
                TAG => self.capture_tag(&id)?,
                _ if id == self.user.to_string() => self.capture_user()?,
                _ => {}
            }
        }
        self.tx.clear_all_dirty()?;
        Ok(())
    }

    fn capture_card(&mut self, id: &str) -> SyncResult<()> {
        let row = self.tx.card(self.user, id)?;
        let loaded = self.state::<CardState, CardShadow>(CARD, id)?;
        let Some(row) = row else {
            // Not ours, or purged.
            if loaded.is_some() {
                self.tx.purge_card(id)?;
            }
            if let Some((mut state, _)) = loaded
                && !state.is_purged()
            {
                let before = state.clone();
                state.versions.clear();
                state.tags.clear();
                self.save_card(id, &before, state, None, None)?;
            }
            return Ok(());
        };
        let is_new = loaded.is_none();
        let (mut state, shadow) = match loaded {
            Some(loaded) => loaded,
            None => (
                CardState {
                    ctx: Context::default(),
                    versions: Vec::new(),
                    tags: BTreeMap::new(),
                    pinned: self.latest(row.is_pinned),
                    favorite: self.latest(row.is_favorite),
                    sort_key: self.latest(row.sort_key.clone()),
                    created_at: row.created_at,
                    updated_at: row.updated_at,
                },
                CardShadow::default(),
            ),
        };
        let before = state.clone();
        let now = CardShadow::of(&row);
        if !is_new && now == shadow {
            // Only links to attachments, or nothing.
            if let Some(i) = state.shown_index() {
                state.versions[i].blobs.extend(row.blobs.iter().cloned());
            }
            if state == before {
                return Ok(());
            }
        }
        if now.hash == shadow.hash {
            self.fill_shown(&mut state, Some(&row));
        } else {
            let body = body_of(&row);
            let at = self.clock.stamp();
            let version = Version {
                dot: self.clock.dot(),
                at,
                hash: now.hash.clone(),
                encrypted: body.is_encrypted(),
                sealed: false,
                trash: Latest {
                    at,
                    value: row.deleted_at,
                },
                blobs: row.blobs.iter().cloned().collect(),
                text: Some(body),
            };
            state.edit(version);
        }
        if row.deleted_at != shadow.trashed {
            let mark = self.latest(row.deleted_at);
            for version in &mut state.versions {
                version.trash = mark.clone();
            }
        }
        for tag in now.tags.difference(&shadow.tags) {
            let dot = self.clock.dot();
            state.ctx.add(dot);
            state.tags.entry(tag.clone()).or_default().insert(dot);
        }
        for tag in shadow.tags.difference(&now.tags) {
            let same = self.same_tag(tag)?;
            state.tags.retain(|t, _| !same.contains(t));
        }
        if now.pinned != state.pinned.value {
            state.pinned = self.latest(now.pinned);
        }
        if now.favorite != state.favorite.value {
            state.favorite = self.latest(now.favorite);
        }
        if now.sort_key != state.sort_key.value {
            state.sort_key = self.latest(now.sort_key);
        }
        state.updated_at = state.updated_at.max(row.updated_at);
        self.save_card(id, &before, state, Some(row), None)
    }

    fn capture_tag(&mut self, id: &str) -> SyncResult<()> {
        let Some(row) = self.tx.tag(self.user, id)? else {
            return Ok(());
        };
        let live = (!row.deleted).then(|| id.to_owned());
        let mut now = TagShadow::of(&row, live);
        let shadow = match self.state::<TagState, TagShadow>(TAG, id)? {
            Some((_, shadow)) => shadow,
            None => {
                let state = TagState {
                    name: self.latest(row.name),
                    color: self.latest(row.color),
                    deleted: self.latest(row.deleted),
                    created_at: row.created_at,
                };
                return self.save_tag(id, &state, &now, None);
            }
        };
        now.stands.clone_from(&shadow.stands);
        if now == shadow {
            return Ok(());
        }
        // Tags with the same name look like one, so a change is to all of them.
        for same in self.same_tag(id)? {
            let Some((mut state, old)) = self.state::<TagState, TagShadow>(TAG, &same)? else {
                continue;
            };
            if now.name != shadow.name {
                state.name = self.latest(now.name.clone());
            }
            if now.color != shadow.color {
                state.color = self.latest(now.color.clone());
            }
            if now.deleted != shadow.deleted {
                state.deleted = self.latest(now.deleted);
            }
            let shadow = if same == id { &now } else { &old };
            self.save_tag(&same, &state, shadow, None)?;
        }
        Ok(())
    }

    fn capture_user(&mut self) -> SyncResult<()> {
        let id = self.user.to_string();
        let now = keys_of(self.tx.user_keys(self.user)?);
        let state = self.state::<UserState, Keys>(USER, &id)?;
        let mut state = match state {
            Some((_, shadow)) if shadow == now => return Ok(()),
            Some((state, _)) => state,
            None => UserState {
                keys: self.latest(now.clone()),
                all: BTreeMap::new(),
            },
        };
        let keys = self.latest(now.clone());
        state.set(keys);
        self.save_user(&state, &now, None)
    }

    // ── from other devices ───────────────────────────────────────────────────

    /// Include what another device published in `store`.
    pub fn merge(&mut self, entities: Vec<Entity>, store: &str) -> SyncResult<()> {
        let mut cards = Vec::new();
        let mut tags_changed = false;
        for entity in entities {
            match entity {
                Entity::User { id, state } if id == self.user.to_string() => {
                    self.merge_user(state, store)?;
                }
                Entity::User { .. } => {}
                Entity::Tag { id, state } => tags_changed |= self.merge_tag(&id, state, store)?,
                Entity::Card { id, state } => cards.push((id, state)),
            }
        }
        if tags_changed {
            self.show_tags()?;
        }
        for (id, state) in cards {
            self.merge_card(&id, state, store)?;
        }
        Ok(())
    }

    /// Whether another device has changes with our name that we did not make: only we number
    /// them, so what we know of each card is always the latest.
    pub fn is_impersonated(&mut self, entities: &[Entity]) -> SyncResult<bool> {
        let device = self.clock.device;
        for entity in entities {
            let Entity::Card { id, state } = entity else {
                continue;
            };
            if !state.ctx.0.contains_key(&device) {
                continue;
            }
            let ours = self.state::<CardState, CardShadow>(CARD, id)?;
            if !ours.is_some_and(|(ours, _)| ours.ctx.includes(&state.ctx, device)) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn merge_user(&mut self, incoming: UserState, store: &str) -> SyncResult<()> {
        self.clock.observe(incoming.keys.at);
        let id = self.user.to_string();
        let state = match self.state::<UserState, Keys>(USER, &id)? {
            Some((mut state, _)) => {
                let before = state.clone();
                state.merge(&incoming);
                if state == before {
                    return Ok(());
                }
                state
            }
            None => incoming,
        };
        let keys = state.keys.value.clone();
        self.tx.write_user_keys(
            self.user,
            &SyncUserKeys {
                lock_hash: keys.lock_hash,
                public_key: keys.public_key,
                secret_key: keys.secret_key,
            },
        )?;
        let now = keys_of(self.tx.user_keys(self.user)?);
        self.save_user(&state, &now, Some(store))
    }

    fn merge_tag(&mut self, id: &str, incoming: TagState, store: &str) -> SyncResult<bool> {
        self.clock.observe(incoming.latest());
        let (state, shadow) = match self.state::<TagState, Option<TagShadow>>(TAG, id)? {
            Some((mut state, shadow)) => {
                let before = state.clone();
                state.merge(&incoming);
                if state == before {
                    return Ok(false);
                }
                (state, shadow)
            }
            None => (incoming, None),
        };
        // The shadow is completed by `show_tags`.
        self.save_tag(id, &state, &shadow, Some(store))?;
        Ok(true)
    }

    fn merge_card(&mut self, id: &str, incoming: CardState, store: &str) -> SyncResult<()> {
        if self.tx.is_foreign_card(self.user, id)? {
            tracing::warn!("a synced card has the id of another user's card; skipped");
            return Ok(());
        }
        self.clock.observe(incoming.latest());
        let row = self.tx.card(self.user, id)?;
        let (before, state) = match self.state::<CardState, CardShadow>(CARD, id)? {
            Some((mut state, _)) => {
                self.fill_shown(&mut state, row.as_ref());
                let before = state.clone();
                state.merge(&incoming);
                if state == before {
                    return Ok(());
                }
                (before, state)
            }
            None => (incoming.clone(), incoming),
        };
        self.save_card(id, &before, state, row, Some(store))
    }

    // ── from the states to the collection ────────────────────────────────────

    /// Put the text of the version shown, which is in the card's row, in the state.
    fn fill_shown(&self, state: &mut CardState, row: Option<&SyncCard>) {
        if let (Some(i), Some(row)) = (state.shown_index(), row) {
            let version = &mut state.versions[i];
            if version.text.is_none() {
                version.text = Some(body_of(row));
            }
        }
    }

    /// Show a complete state in the card's row, store it and queue it. `before` is the state
    /// it comes from; `source`, the store that already has the news.
    fn save_card(
        &mut self,
        id: &str,
        before: &CardState,
        mut state: CardState,
        row: Option<SyncCard>,
        source: Option<&str>,
    ) -> SyncResult<()> {
        let sealed = self.seal_versions(id, &mut state)?;
        let was_readable = before.shown().is_some_and(|v| !v.encrypted && !v.sealed);
        self.store_card(id, &mut state, row)?;

        // Our own older objects still have text that has to go.
        let hidden = was_readable && state.shown().is_none_or(|v| v.encrypted || v.sealed);
        if sealed || hidden {
            for store in self.stores.clone() {
                self.tx.requeue_neighbours(&store, CARD, id)?;
            }
        }
        let kept = state.blobs();
        for blob in before.blobs().difference(&kept) {
            for store in &self.stores {
                self.tx.queue_drop(store, blob)?;
            }
        }
        self.publish(CARD, id, if sealed { None } else { source })
    }

    /// Bring a card's row in line with its complete state, and store the state without the
    /// text that is in the row.
    fn store_card(
        &mut self,
        id: &str,
        state: &mut CardState,
        row: Option<SyncCard>,
    ) -> SyncResult<()> {
        let shadow = if let Some(i) = state.shown_index() {
            let shadow = self.show_card(id, state, i, row)?;
            state.versions[i].text = None;
            shadow
        } else {
            if row.is_some() {
                self.tx.purge_card(id)?;
            }
            CardShadow::default()
        };
        self.tx.set_entity(
            CARD,
            id,
            &serde_json::to_string(&state)?,
            &serde_json::to_string(&shadow)?,
            state.conflicts().count(),
        )?;
        Ok(())
    }

    /// Write version `i` in the card's row, if it is not there already.
    fn show_card(
        &mut self,
        id: &str,
        state: &CardState,
        i: usize,
        row: Option<SyncCard>,
    ) -> SyncResult<CardShadow> {
        let version = &state.versions[i];
        let Some(body) = &version.text else {
            return Err(notechest_db::DbError::Corrupt("synced card without text".into()).into());
        };
        let aliases = self.aliases()?;
        let tags = state
            .tags
            .keys()
            .filter_map(|t| aliases.get(t)?.clone())
            .collect();
        let mut blobs = version.blobs.clone();
        let no_store = self.stores.is_empty();
        if !body.is_encrypted() || no_store || self.stores.iter().any(|s| is_peer(s)) {
            // Kept at hand for the user to choose. Not for an encrypted card if stores are
            // all there is, and so have them: they may be readable.
            blobs.extend(state.blobs());
        }
        let wanted = SyncCard {
            id: id.to_owned(),
            title: body.title.clone(),
            content: body.content.clone(),
            plain_text: body.plain_text.clone(),
            lock_mode: body.lock_mode.clone(),
            encrypted: body.encrypted.clone(),
            owner_key: body.owner_key.clone(),
            is_pinned: state.pinned.value,
            is_favorite: state.favorite.value,
            sort_key: state.sort_key.value.clone(),
            created_at: state.created_at,
            updated_at: state.updated_at,
            deleted_at: state.trashed_at(),
            tags,
            blobs: blobs.into_iter().collect(),
        };
        if let Some(row) = &row {
            let same_links = wanted.blobs.iter().all(|b| row.blobs.contains(b));
            let same = SyncCard {
                blobs: row.blobs.clone(),
                created_at: row.created_at,
                updated_at: row.updated_at,
                ..wanted.clone()
            };
            if same_links && same == *row {
                return Ok(CardShadow::of(row));
            }
        }
        self.hid_text |= self.tx.write_card(self.user, &wanted)?;
        let row = self
            .tx
            .card(self.user, id)?
            .ok_or_else(|| notechest_db::DbError::Corrupt("synced card not written".into()))?;
        Ok(CardShadow::of(&row))
    }

    /// Encrypt readable versions of a card that is encrypted, exactly as the app encrypts a
    /// card. Returns whether there were any.
    fn seal_versions(&mut self, id: &str, state: &mut CardState) -> SyncResult<bool> {
        if !state.versions.iter().any(|v| v.encrypted) {
            return Ok(false);
        }
        let mut public_key = None;
        let mut sealed = false;
        for version in &mut state.versions {
            let Some(body) = version.text.as_mut().filter(|b| !b.is_encrypted()) else {
                continue;
            };
            if public_key.is_none() {
                public_key = self.tx.user_keys(self.user)?.public_key;
            }
            let Some(public) = &public_key else {
                // The user's keys have not arrived. They travel before the cards, so this
                // is a store with missing files; it is retried when the card changes.
                tracing::warn!("no key to protect an older version of an encrypted card");
                return Ok(sealed);
            };
            let key = CardKey::generate()?;
            let payload: EncryptedPayload =
                notechest_crypto::encrypt_with_key(&body.content, &key, id.as_bytes())?;
            *body = Body {
                title: std::mem::take(&mut body.title),
                content: String::new(),
                plain_text: String::new(),
                lock_mode: LockMode::Encrypted.as_str().to_owned(),
                encrypted: Some(serde_json::to_string(&payload)?),
                owner_key: Some(notechest_crypto::wrap_card_key(&key, public, id)?),
            };
            version.hash = body.hash();
            version.sealed = true;
            sealed = true;
        }
        self.hid_text |= sealed;
        Ok(sealed)
    }

    /// Bring the tag rows in line with the states. Two devices may each create a tag with
    /// the same name: the oldest id stands for all, the same everywhere.
    fn show_tags(&mut self) -> SyncResult<()> {
        self.aliases = None;
        let aliases = self.aliases()?;
        let mut changed = Vec::new();
        for id in self.tx.entity_ids(TAG)? {
            let Some((state, shadow)) = self.state::<TagState, Option<TagShadow>>(TAG, &id)? else {
                continue;
            };
            let stands = aliases.get(&id).cloned().flatten();
            let row = SyncTag {
                deleted: stands.as_ref() != Some(&id),
                id,
                name: state.name.value.clone(),
                color: state.color.value.clone(),
                created_at: state.created_at,
            };
            let now = TagShadow::of(&row, stands);
            if shadow != Some(now.clone()) {
                changed.push((row, state, now));
            }
        }
        let rows: Vec<SyncTag> = changed.iter().map(|(row, _, _)| row.clone()).collect();
        self.tx.write_tags(self.user, &rows)?;
        let mut cards = BTreeSet::new();
        for (row, state, now) in &changed {
            self.tx.set_entity(
                TAG,
                &row.id,
                &serde_json::to_string(state)?,
                &serde_json::to_string(now)?,
                0,
            )?;
            cards.extend(self.tx.cards_mentioning(&row.id)?);
        }
        for id in cards {
            if let Some(mut state) = self.card_state(&id)? {
                let row = self.tx.card(self.user, &id)?;
                self.store_card(&id, &mut state, row)?;
            }
        }
        Ok(())
    }

    fn aliases(&mut self) -> SyncResult<BTreeMap<String, Option<String>>> {
        if let Some(aliases) = &self.aliases {
            return Ok(aliases.clone());
        }
        let mut by_name: BTreeMap<String, String> = BTreeMap::new();
        let mut aliases = BTreeMap::new();
        // Ids come in order, so the first of each name is the one that stays.
        for id in self.tx.entity_ids(TAG)? {
            let Some((state, _)) = self.state::<TagState, Option<TagShadow>>(TAG, &id)? else {
                continue;
            };
            let stands = (!state.deleted.value).then(|| {
                by_name
                    .entry(state.name.value.to_ascii_lowercase())
                    .or_insert_with(|| id.clone())
                    .clone()
            });
            aliases.insert(id, stands);
        }
        self.aliases = Some(aliases.clone());
        Ok(aliases)
    }

    /// The tags that look the same as `id`, itself included.
    fn same_tag(&mut self, id: &str) -> SyncResult<BTreeSet<String>> {
        let aliases = self.aliases()?;
        let mut same = BTreeSet::from([id.to_owned()]);
        if let Some(Some(stands)) = aliases.get(id) {
            same.extend(
                aliases
                    .iter()
                    .filter(|(_, s)| s.as_ref() == Some(stands))
                    .map(|(t, _)| t.clone()),
            );
        }
        Ok(same)
    }

    fn save_tag(
        &mut self,
        id: &str,
        state: &TagState,
        shadow: &impl Serialize,
        source: Option<&str>,
    ) -> SyncResult<()> {
        self.aliases = None;
        self.tx.set_entity(
            TAG,
            id,
            &serde_json::to_string(state)?,
            &serde_json::to_string(shadow)?,
            0,
        )?;
        self.publish(TAG, id, source)
    }

    fn save_user(
        &mut self,
        state: &UserState,
        shadow: &Keys,
        source: Option<&str>,
    ) -> SyncResult<()> {
        let id = self.user.to_string();
        self.tx.set_entity(
            USER,
            &id,
            &serde_json::to_string(state)?,
            &serde_json::to_string(shadow)?,
            0,
        )?;
        self.publish(USER, &id, source)
    }

    // ── reading, conflicts and identity ──────────────────────────────────────

    /// The complete state of an entity, to publish it.
    pub fn entity(&mut self, kind: &str, id: &str) -> SyncResult<Option<Entity>> {
        let owned = id.to_owned();
        Ok(match kind {
            CARD => self
                .card_state(id)?
                .map(|state| Entity::Card { id: owned, state }),
            TAG => self
                .state::<TagState, Option<TagShadow>>(kind, id)?
                .map(|(state, _)| Entity::Tag { id: owned, state }),
            _ => self
                .state::<UserState, Keys>(kind, id)?
                .map(|(state, _)| Entity::User { id: owned, state }),
        })
    }

    /// The complete state of a card.
    pub fn card_state(&mut self, id: &str) -> SyncResult<Option<CardState>> {
        let Some((mut state, _)) = self.state::<CardState, CardShadow>(CARD, id)? else {
            return Ok(None);
        };
        let row = self.tx.card(self.user, id)?;
        self.fill_shown(&mut state, row.as_ref());
        Ok(Some(state))
    }

    /// Leave a single version of a card: a new one, with the text of `chosen`. It has to be
    /// new, or two devices choosing differently would each delete the other's choice.
    pub fn choose(&mut self, id: &str, mut state: CardState, chosen: usize) -> SyncResult<()> {
        let before = state.clone();
        let Some(body) = state.versions.get(chosen).and_then(|v| v.text.clone()) else {
            return Err(SyncError::NoSuchVersion);
        };
        let old = state.versions.swap_remove(chosen);
        state.versions.clear();
        state.edit(Version {
            dot: self.clock.dot(),
            at: self.clock.stamp(),
            hash: body.hash(),
            encrypted: body.is_encrypted(),
            sealed: false,
            text: Some(body),
            ..old
        });
        let row = self.tx.card(self.user, id)?;
        self.save_card(id, &before, state, row, None)
    }

    /// Add a version nobody chose yet, next to the one shown.
    pub fn set_aside(
        &mut self,
        id: &str,
        body: Body,
        blobs: BTreeSet<String>,
        at: Stamp,
    ) -> SyncResult<()> {
        let Some(mut state) = self.card_state(id)? else {
            return Err(SyncError::NoSuchVersion);
        };
        let before = state.clone();
        let Some(shown) = state.shown() else {
            return Err(SyncError::NoSuchVersion);
        };
        let version = Version {
            dot: self.clock.dot(),
            at,
            hash: body.hash(),
            encrypted: body.is_encrypted(),
            sealed: false,
            trash: shown.trash.clone(),
            blobs,
            text: Some(body),
        };
        state.ctx.add(version.dot);
        state.versions.push(version);
        state.versions.sort_by_key(|v| v.dot);
        let row = self.tx.card(self.user, id)?;
        self.save_card(id, &before, state, row, None)
    }

    /// Become another device: a copy of this database is using the same identity. Changes
    /// after number `last` were made separately by both, under the same numbers.
    pub fn renew_identity(&mut self, last: u64) -> SyncResult<()> {
        let old = self.clock.device;
        let mut clock = Clock::new(DeviceId(uuid::Uuid::now_v7()));
        clock.observe(self.clock.stamp());
        for id in self.tx.entity_ids(CARD)? {
            if let Some(mut state) = self.card_state(&id)? {
                let row = self.tx.card(self.user, &id)?;
                state.restamp(old, last, || clock.dot());
                self.store_card(&id, &mut state, row)?;
            }
        }
        self.clock = clock;
        let mut retired: Vec<DeviceId> = load(self.tx, RETIRED)?.unwrap_or_default();
        retired.push(old);
        let retired = serde_json::to_string(&retired)?;
        self.tx.set_meta(RETIRED, &retired)?;
        self.tx.delete_all_objects()?;
        // What the other copy made was taken for known, so it is read again.
        self.tx.unsee_all()?;
        for store in &self.stores {
            self.tx.queue_all(store)?;
        }
        self.restart_peers()
    }

    /// Store which stores are in use.
    pub fn save_stores(&mut self) -> SyncResult<()> {
        let stores = serde_json::to_string(&self.stores)?;
        Ok(self.tx.set_meta(STORES, &stores)?)
    }

    /// The first entities queued for a store, with what [`SyncTx::unqueue`] needs.
    #[allow(clippy::type_complexity)]
    pub fn queued_entities(
        &mut self,
        store: &str,
        limit: i64,
        max_bytes: usize,
    ) -> SyncResult<(Vec<Entity>, Vec<(String, String, i64)>)> {
        let mut entities = Vec::new();
        let mut items = Vec::new();
        let mut bytes = 0;
        for (kind, id, generation) in self.tx.queued(store, limit)? {
            let entity = self.entity(&kind, &id)?;
            let size = serde_json::to_vec(&entity)?.len();
            if !entities.is_empty() && bytes + size > max_bytes {
                break;
            }
            bytes += size;
            entities.extend(entity);
            items.push((kind, id, generation));
        }
        Ok((entities, items))
    }
}
