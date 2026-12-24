//! Storage for the sync engine (`notechest-sync`): its own tables, and reading and writing
//! cards, tags and keys as another device left them.
//!
//! Only the engine uses this. It works inside [`Database::sync_tx`], so merging a change,
//! writing it to the cards and remembering it is one transaction. Nothing here checks
//! permissions or logs activity: the other device already did.

use std::collections::BTreeSet;

use diesel::prelude::*;
use notechest_core::{Actor, Card, CardId, LockMode, RevisionId, UserId, now_millis};
use serde::{Deserialize, Serialize};

use crate::rows::{CardRow, RevisionRow, TagRow, parse_payload};
use crate::schema::{
    activity, api_keys, blobs, card_blobs, card_keys, card_revisions, card_shares, card_tags,
    cards, sync_dirty, sync_entities, sync_items, sync_meta, sync_objects, sync_pending, sync_seen,
    sync_wanted, tags, users,
};
use crate::{ContentUpdate, Database, DbError, DbResult};

/// Versions of a card kept when another device's edit replaces the local text.
const KEPT_REVISIONS: i64 = 50;

/// A card as it is synced: the owner's view, without history or sharing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncCard {
    /// Card id (UUID text).
    pub id: String,
    /// Title in plain text.
    pub title: String,
    /// Document JSON; empty when encrypted.
    pub content: String,
    /// Plain text of the document, for search; empty when encrypted.
    pub plain_text: String,
    /// [`LockMode`] name.
    pub lock_mode: String,
    /// Encrypted payload JSON.
    pub encrypted: Option<String>,
    /// The card key wrapped for the owner.
    pub owner_key: Option<String>,
    /// Pinned to the top.
    pub is_pinned: bool,
    /// Marked as favourite.
    pub is_favorite: bool,
    /// Manual order key.
    pub sort_key: String,
    /// Creation time (ms).
    pub created_at: i64,
    /// Last change (ms).
    pub updated_at: i64,
    /// When it went to the recycle bin (ms).
    pub deleted_at: Option<i64>,
    /// Live tags.
    pub tags: BTreeSet<String>,
    /// Attachments the card uses, here or not.
    pub blobs: Vec<String>,
}

/// A tag as it is synced.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncTag {
    /// Tag id (UUID text).
    pub id: String,
    /// Name.
    pub name: String,
    /// Colour.
    pub color: String,
    /// Creation time (ms).
    pub created_at: i64,
    /// Whether it was deleted.
    pub deleted: bool,
}

/// What opens the protected cards of a user.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncUserKeys {
    /// Hash that verifies the lock password.
    pub lock_hash: Option<String>,
    /// Public key (base64).
    pub public_key: Option<String>,
    /// Secret key sealed under the lock password (payload JSON).
    pub secret_key: Option<String>,
}

impl std::fmt::Debug for SyncUserKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SyncUserKeys(..)")
    }
}

/// An own change object recorded in a store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncObject {
    /// Name in the store.
    pub name: String,
    /// Position in this device's sequence.
    pub seq: i64,
    /// The device's change counter when it was written.
    pub counter: i64,
    /// How far it got.
    pub status: SyncObjectStatus,
}

/// How far an own object got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncObjectStatus {
    /// The upload started; it may or may not be there.
    Uploading,
    /// It is in the store.
    Uploaded,
    /// It was deleted, but a store may bring it back.
    Deleted,
}

/// `(kind, id)` of an entity.
pub type SyncKey = (String, String);

#[derive(QueryableByName)]
struct ItemRow {
    #[diesel(sql_type = diesel::sql_types::Text)]
    name: String,
    #[diesel(sql_type = diesel::sql_types::Text)]
    kind: String,
    #[diesel(sql_type = diesel::sql_types::Text)]
    id: String,
}

/// `(mime, file name, bytes)` of an attachment.
pub type SyncBlob = (String, Option<String>, Vec<u8>);

/// The open transaction of [`Database::sync_tx`].
pub struct SyncTx<'a> {
    conn: &'a mut SqliteConnection,
}

impl std::fmt::Debug for SyncTx<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SyncTx(..)")
    }
}

/// Lets any error type leave the transaction while Diesel sees only its own.
enum TxError<E> {
    Caller(E),
    Query(diesel::result::Error),
}

impl<E> From<diesel::result::Error> for TxError<E> {
    fn from(e: diesel::result::Error) -> Self {
        Self::Query(e)
    }
}

impl Database {
    /// Run `f` in one transaction with the sync engine's view of the database. Any error
    /// rolls everything back.
    pub fn sync_tx<T, E: From<DbError>>(
        &self,
        f: impl FnOnce(&mut SyncTx<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        let mut out = None;
        self.with(|conn| {
            out = Some(conn.transaction(|conn| f(&mut SyncTx { conn }).map_err(TxError::Caller)));
            Ok(())
        })?;
        match out {
            Some(Ok(v)) => Ok(v),
            Some(Err(TxError::Caller(e))) => Err(e),
            Some(Err(TxError::Query(e))) => Err(DbError::Query(e).into()),
            None => Err(DbError::Corrupt("sync transaction did not run".into()).into()),
        }
    }

    /// Fold the write-ahead log into the database, so text a remote change encrypted does
    /// not stay readable in it.
    pub fn sync_checkpoint(&self) -> DbResult<()> {
        self.with(crate::cards::checkpoint_wal)
    }
}

impl SyncTx<'_> {
    // ── engine state ─────────────────────────────────────────────────────────

    /// A stored value of the engine.
    pub fn meta(&mut self, key: &str) -> DbResult<Option<String>> {
        Ok(sync_meta::table
            .find(key)
            .select(sync_meta::value)
            .first(self.conn)
            .optional()?)
    }

    /// Store a value of the engine.
    pub fn set_meta(&mut self, key: &str, value: &str) -> DbResult<()> {
        diesel::replace_into(sync_meta::table)
            .values((sync_meta::key.eq(key), sync_meta::value.eq(value)))
            .execute(self.conn)?;
        Ok(())
    }

    /// Forget a value of the engine.
    pub fn delete_meta(&mut self, key: &str) -> DbResult<()> {
        diesel::delete(sync_meta::table.find(key)).execute(self.conn)?;
        Ok(())
    }

    /// Forget everything about syncing. Cards, tags and attachments stay.
    pub fn reset(&mut self) -> DbResult<()> {
        diesel::delete(sync_meta::table).execute(self.conn)?;
        diesel::delete(sync_dirty::table).execute(self.conn)?;
        diesel::delete(sync_entities::table).execute(self.conn)?;
        diesel::delete(sync_pending::table).execute(self.conn)?;
        self.delete_all_objects()?;
        diesel::delete(sync_seen::table).execute(self.conn)?;
        diesel::delete(sync_wanted::table).execute(self.conn)?;
        Ok(())
    }

    /// `(kind, id)` of everything changed since it was last cleared.
    pub fn dirty(&mut self) -> DbResult<Vec<(String, String)>> {
        Ok(sync_dirty::table
            .select((sync_dirty::kind, sync_dirty::id))
            .order((sync_dirty::kind.desc(), sync_dirty::id.asc()))
            .load(self.conn)?)
    }

    /// Forget every change mark: the engine wrote them itself.
    pub fn clear_all_dirty(&mut self) -> DbResult<()> {
        diesel::delete(sync_dirty::table).execute(self.conn)?;
        Ok(())
    }

    /// Whether something changed here that `store` does not have.
    pub fn has_news(&mut self, store: &str) -> DbResult<bool> {
        let dirty: i64 = sync_dirty::table.count().get_result(self.conn)?;
        Ok(dirty > 0 || !self.queued(store, 1)?.is_empty())
    }

    /// Forget a store that is not used any more.
    pub fn forget_store(&mut self, store: &str) -> DbResult<()> {
        diesel::delete(sync_items::table.filter(sync_items::store.eq(store))).execute(self.conn)?;
        diesel::delete(sync_objects::table.filter(sync_objects::store.eq(store)))
            .execute(self.conn)?;
        diesel::delete(sync_pending::table.filter(sync_pending::store.eq(store)))
            .execute(self.conn)?;
        diesel::delete(sync_seen::table.filter(sync_seen::store.eq(store))).execute(self.conn)?;
        Ok(())
    }

    /// Ids of all cards (in the recycle bin too) and of all tags of `user`.
    pub fn owned_ids(&mut self, user: UserId) -> DbResult<(Vec<String>, Vec<String>)> {
        let user = user.to_string();
        Ok((
            cards::table
                .filter(cards::owner_id.eq(&user))
                .select(cards::id)
                .load(self.conn)?,
            tags::table
                .filter(tags::owner_id.eq(&user))
                .select(tags::id)
                .load(self.conn)?,
        ))
    }

    /// Mark all cards and tags of `user`, and their keys, as changed.
    pub fn mark_all_dirty(&mut self, user: UserId) -> DbResult<()> {
        let user = user.to_string();
        for sql in [
            "INSERT OR IGNORE INTO sync_dirty SELECT 'card', id FROM cards WHERE owner_id = ?",
            "INSERT OR IGNORE INTO sync_dirty SELECT 'tag', id FROM tags WHERE owner_id = ?",
            "INSERT OR IGNORE INTO sync_dirty SELECT 'user', id FROM users WHERE id = ?",
        ] {
            diesel::sql_query(sql)
                .bind::<diesel::sql_types::Text, _>(&user)
                .execute(self.conn)?;
        }
        Ok(())
    }

    /// `(state, shadow)` of an entity.
    pub fn entity(&mut self, kind: &str, id: &str) -> DbResult<Option<(String, String)>> {
        Ok(sync_entities::table
            .find((kind, id))
            .select((sync_entities::state, sync_entities::shadow))
            .first(self.conn)
            .optional()?)
    }

    /// Store the state of an entity.
    pub fn set_entity(
        &mut self,
        kind: &str,
        id: &str,
        state: &str,
        shadow: &str,
        conflicts: usize,
    ) -> DbResult<()> {
        diesel::replace_into(sync_entities::table)
            .values((
                sync_entities::kind.eq(kind),
                sync_entities::id.eq(id),
                sync_entities::state.eq(state),
                sync_entities::shadow.eq(shadow),
                sync_entities::conflicts.eq(i64::try_from(conflicts).unwrap_or(i64::MAX)),
            ))
            .execute(self.conn)?;
        Ok(())
    }

    /// Ids of every entity of a kind, in order.
    pub fn entity_ids(&mut self, kind: &str) -> DbResult<Vec<String>> {
        Ok(sync_entities::table
            .filter(sync_entities::kind.eq(kind))
            .order(sync_entities::id.asc())
            .select(sync_entities::id)
            .load(self.conn)?)
    }

    /// Cards whose state mentions a tag or attachment.
    pub fn cards_mentioning(&mut self, id: &str) -> DbResult<Vec<String>> {
        Ok(sync_entities::table
            .filter(sync_entities::kind.eq("card"))
            .filter(sync_entities::state.like(format!("%{id}%")))
            .select(sync_entities::id)
            .load(self.conn)?)
    }

    /// Cards with versions the user has to choose between.
    pub fn conflicted_cards(&mut self) -> DbResult<Vec<String>> {
        Ok(sync_entities::table
            .filter(sync_entities::kind.eq("card"))
            .filter(sync_entities::conflicts.gt(0))
            .order(sync_entities::id.asc())
            .select(sync_entities::id)
            .load(self.conn)?)
    }

    // ── what each store has ──────────────────────────────────────────────────

    /// Queue an entity for a store.
    pub fn queue(&mut self, store: &str, kind: &str, id: &str) -> DbResult<()> {
        diesel::sql_query(
            "INSERT INTO sync_pending (store, kind, id, gen) VALUES (?, ?, ?, 1)
             ON CONFLICT (store, kind, id) DO UPDATE SET gen = gen + 1",
        )
        .bind::<diesel::sql_types::Text, _>(store)
        .bind::<diesel::sql_types::Text, _>(kind)
        .bind::<diesel::sql_types::Text, _>(id)
        .execute(self.conn)?;
        Ok(())
    }

    /// Queue every known entity for a store.
    pub fn queue_all(&mut self, store: &str) -> DbResult<()> {
        diesel::sql_query(
            "INSERT INTO sync_pending (store, kind, id, gen)
             SELECT ?, kind, id, 1 FROM sync_entities WHERE true
             ON CONFLICT (store, kind, id) DO UPDATE SET gen = gen + 1",
        )
        .bind::<diesel::sql_types::Text, _>(store)
        .execute(self.conn)?;
        Ok(())
    }

    /// `(kind, id, generation)` waiting for a store. Tags and keys come before the cards
    /// that need them.
    pub fn queued(&mut self, store: &str, limit: i64) -> DbResult<Vec<(String, String, i64)>> {
        Ok(sync_pending::table
            .filter(sync_pending::store.eq(store))
            .filter(sync_pending::kind.ne("drop"))
            .order((sync_pending::kind.desc(), sync_pending::id.asc()))
            .limit(limit)
            .select((
                sync_pending::kind,
                sync_pending::id,
                sync_pending::generation,
            ))
            .load(self.conn)?)
    }

    /// An entity reached a store, unless it changed again since `generation`.
    pub fn unqueue(&mut self, store: &str, kind: &str, id: &str, generation: i64) -> DbResult<()> {
        diesel::delete(
            sync_pending::table
                .find((store, kind, id))
                .filter(sync_pending::generation.eq(generation)),
        )
        .execute(self.conn)?;
        Ok(())
    }

    /// Note that an attachment stopped being used, now, and may have to leave a store.
    pub fn queue_drop(&mut self, store: &str, id: &str) -> DbResult<()> {
        diesel::replace_into(sync_pending::table)
            .values((
                sync_pending::store.eq(store),
                sync_pending::kind.eq("drop"),
                sync_pending::id.eq(id),
                sync_pending::generation.eq(now_millis()),
            ))
            .execute(self.conn)?;
        Ok(())
    }

    /// Attachments that stopped being used until `until` (ms) and are still in a store.
    pub fn queued_drops(&mut self, store: &str, until: i64) -> DbResult<Vec<String>> {
        Ok(sync_pending::table
            .filter(sync_pending::store.eq(store))
            .filter(sync_pending::kind.eq("drop"))
            .filter(sync_pending::generation.le(until))
            .select(sync_pending::id)
            .load(self.conn)?)
    }

    /// An unused attachment was dealt with.
    pub fn unqueue_drop(&mut self, store: &str, id: &str) -> DbResult<()> {
        diesel::delete(sync_pending::table.find((store, "drop", id))).execute(self.conn)?;
        Ok(())
    }

    /// Own objects in a store, in sequence, deleted ones included.
    pub fn objects(&mut self, store: &str) -> DbResult<Vec<SyncObject>> {
        Ok(sync_objects::table
            .filter(sync_objects::store.eq(store))
            .order((sync_objects::seq.asc(), sync_objects::name.asc()))
            .select((
                sync_objects::name,
                sync_objects::seq,
                sync_objects::counter,
                sync_objects::status,
            ))
            .load::<(String, i64, i64, i64)>(self.conn)?
            .into_iter()
            .map(|(name, seq, counter, status)| SyncObject {
                name,
                seq,
                counter,
                status: match status {
                    0 => SyncObjectStatus::Uploading,
                    1 => SyncObjectStatus::Uploaded,
                    _ => SyncObjectStatus::Deleted,
                },
            })
            .collect())
    }

    /// Record an own object about to be uploaded, and what it contains.
    pub fn add_object(
        &mut self,
        store: &str,
        name: &str,
        seq: i64,
        counter: i64,
        items: &[SyncKey],
    ) -> DbResult<()> {
        diesel::insert_into(sync_objects::table)
            .values((
                sync_objects::store.eq(store),
                sync_objects::name.eq(name),
                sync_objects::seq.eq(seq),
                sync_objects::counter.eq(counter),
                sync_objects::status.eq(0),
            ))
            .execute(self.conn)?;
        for (kind, id) in items {
            diesel::insert_into(sync_items::table)
                .values((
                    sync_items::store.eq(store),
                    sync_items::name.eq(name),
                    sync_items::kind.eq(kind),
                    sync_items::id.eq(id),
                ))
                .execute(self.conn)?;
        }
        Ok(())
    }

    /// An own object was uploaded.
    pub fn object_uploaded(&mut self, store: &str, name: &str) -> DbResult<()> {
        diesel::update(sync_objects::table.find((store, name)))
            .set(sync_objects::status.eq(1))
            .execute(self.conn)?;
        Ok(())
    }

    /// An own object was deleted from the store. Its name is remembered.
    pub fn object_deleted(&mut self, store: &str, name: &str) -> DbResult<()> {
        diesel::update(sync_objects::table.find((store, name)))
            .set(sync_objects::status.eq(2))
            .execute(self.conn)?;
        diesel::delete(
            sync_items::table
                .filter(sync_items::store.eq(store))
                .filter(sync_items::name.eq(name)),
        )
        .execute(self.conn)?;
        Ok(())
    }

    /// Forget own objects in every store (this copy got a new identity).
    pub fn delete_all_objects(&mut self) -> DbResult<()> {
        diesel::delete(sync_objects::table).execute(self.conn)?;
        diesel::delete(sync_items::table).execute(self.conn)?;
        Ok(())
    }

    /// `(object, entity)` for the latest object that contains each entity.
    pub fn live_items(&mut self, store: &str) -> DbResult<Vec<(String, SyncKey)>> {
        let rows: Vec<ItemRow> = diesel::sql_query(
            // With MAX, SQLite takes the other columns from the row that has it.
            "SELECT i.name AS name, i.kind AS kind, i.id AS id, MAX(o.seq)
             FROM sync_items i
             JOIN sync_objects o ON o.store = i.store AND o.name = i.name
             WHERE i.store = ? GROUP BY i.kind, i.id",
        )
        .bind::<diesel::sql_types::Text, _>(store)
        .load(self.conn)?;
        Ok(rows.into_iter().map(|r| (r.name, (r.kind, r.id))).collect())
    }

    /// Queue everything that shares an own object with an entity, so the objects with its
    /// old content are superseded and go away.
    pub fn requeue_neighbours(&mut self, store: &str, kind: &str, id: &str) -> DbResult<()> {
        diesel::sql_query(
            "INSERT INTO sync_pending (store, kind, id, gen)
             SELECT DISTINCT i.store, i.kind, i.id, 1 FROM sync_items i
             WHERE i.store = ?1 AND i.name IN (
                 SELECT name FROM sync_items WHERE store = ?1 AND kind = ?2 AND id = ?3)
             ON CONFLICT (store, kind, id) DO UPDATE SET gen = gen + 1",
        )
        .bind::<diesel::sql_types::Text, _>(store)
        .bind::<diesel::sql_types::Text, _>(kind)
        .bind::<diesel::sql_types::Text, _>(id)
        .execute(self.conn)?;
        Ok(())
    }

    /// Objects of other devices already merged from a store.
    pub fn seen(&mut self, store: &str) -> DbResult<BTreeSet<String>> {
        Ok(sync_seen::table
            .filter(sync_seen::store.eq(store))
            .select(sync_seen::name)
            .load(self.conn)?
            .into_iter()
            .collect())
    }

    /// Remember an object was merged.
    pub fn set_seen(&mut self, store: &str, name: &str) -> DbResult<()> {
        diesel::replace_into(sync_seen::table)
            .values((sync_seen::store.eq(store), sync_seen::name.eq(name)))
            .execute(self.conn)?;
        Ok(())
    }

    /// Forget a merged object that is gone from the store.
    pub fn unsee(&mut self, store: &str, name: &str) -> DbResult<()> {
        diesel::delete(sync_seen::table.find((store, name))).execute(self.conn)?;
        Ok(())
    }

    /// Forget which objects were merged, to read them all again.
    pub fn unsee_all(&mut self) -> DbResult<()> {
        diesel::delete(sync_seen::table).execute(self.conn)?;
        Ok(())
    }

    // ── cards ────────────────────────────────────────────────────────────────

    /// A card of `owner`; `None` if it does not exist or belongs to someone else.
    pub fn card(&mut self, owner: UserId, id: &str) -> DbResult<Option<SyncCard>> {
        let owner = owner.to_string();
        let row: Option<CardRow> = cards::table
            .find(id)
            .filter(cards::owner_id.eq(&owner))
            .select(CardRow::as_select())
            .first(self.conn)
            .optional()?;
        let Some(row) = row else { return Ok(None) };
        let owner_key = card_keys::table
            .find((id, &owner))
            .select(card_keys::wrapped)
            .first(self.conn)
            .optional()?;
        let tags = card_tags::table
            .filter(card_tags::card_id.eq(id))
            .filter(card_tags::deleted_at.is_null())
            .select(card_tags::tag_id)
            .load::<String>(self.conn)?;
        // One that has not arrived is still used, even if the card was edited meanwhile.
        let mut blobs: BTreeSet<String> = card_blobs::table
            .filter(card_blobs::card_id.eq(id))
            .select(card_blobs::blob_id)
            .load(self.conn)?
            .into_iter()
            .collect();
        blobs.extend(
            sync_wanted::table
                .filter(sync_wanted::card_id.eq(id))
                .select(sync_wanted::blob_id)
                .load::<String>(self.conn)?,
        );
        Ok(Some(SyncCard {
            id: row.id,
            title: row.title,
            content: row.content,
            plain_text: row.plain_text,
            lock_mode: row.lock_mode,
            encrypted: row.encrypted,
            owner_key,
            is_pinned: row.is_pinned,
            is_favorite: row.is_favorite,
            sort_key: row.sort_key,
            created_at: row.created_at,
            updated_at: row.updated_at,
            deleted_at: row.deleted_at,
            tags: tags.into_iter().collect(),
            blobs: blobs.into_iter().collect(),
        }))
    }

    /// Whether the id is taken by a card of another user.
    pub fn is_foreign_card(&mut self, owner: UserId, id: &str) -> DbResult<bool> {
        let found: Option<String> = cards::table
            .find(id)
            .select(cards::owner_id)
            .first(self.conn)
            .optional()?;
        Ok(found.is_some_and(|o| o != owner.to_string()))
    }

    /// Write a card as merged. Links to tags or attachments that are not here yet are left
    /// out; the attachments are remembered as wanted. Returns whether readable text was
    /// replaced by its encrypted form (see [`Database::sync_checkpoint`]).
    pub fn write_card(&mut self, owner: UserId, card: &SyncCard) -> DbResult<bool> {
        let owner = owner.to_string();
        let old: Option<CardRow> = cards::table
            .find(&card.id)
            .select(CardRow::as_select())
            .first(self.conn)
            .optional()?;
        let encrypted = card.lock_mode == LockMode::Encrypted.as_str();
        let mut hid_text = false;
        if let Some(old) = &old {
            hid_text = self.keep_history(old, card, encrypted)?;
            diesel::update(cards::table.find(&card.id))
                .set((
                    cards::title.eq(&card.title),
                    cards::content.eq(&card.content),
                    cards::plain_text.eq(&card.plain_text),
                    cards::lock_mode.eq(&card.lock_mode),
                    cards::encrypted.eq(&card.encrypted),
                    cards::is_pinned.eq(card.is_pinned),
                    cards::is_favorite.eq(card.is_favorite),
                    cards::sort_key.eq(&card.sort_key),
                    cards::updated_at.eq(card.updated_at),
                    cards::deleted_at.eq(card.deleted_at),
                    cards::updated_by.eq(&owner),
                    cards::rev.eq(cards::rev + 1),
                ))
                .execute(self.conn)?;
        } else {
            diesel::insert_into(cards::table)
                .values(&CardRow {
                    id: card.id.clone(),
                    owner_id: owner.clone(),
                    title: card.title.clone(),
                    content: card.content.clone(),
                    plain_text: card.plain_text.clone(),
                    lock_mode: card.lock_mode.clone(),
                    encrypted: card.encrypted.clone(),
                    is_pinned: card.is_pinned,
                    is_favorite: card.is_favorite,
                    sort_key: card.sort_key.clone(),
                    created_at: card.created_at,
                    updated_at: card.updated_at,
                    deleted_at: card.deleted_at,
                    rev: 1,
                    updated_by: Some(owner.clone()),
                })
                .execute(self.conn)?;
        }
        match &card.owner_key {
            Some(wrapped) if encrypted => {
                diesel::replace_into(card_keys::table)
                    .values((
                        card_keys::card_id.eq(&card.id),
                        card_keys::user_id.eq(&owner),
                        card_keys::wrapped.eq(wrapped),
                        card_keys::created_at.eq(card.updated_at),
                    ))
                    .execute(self.conn)?;
            }
            _ => {
                diesel::delete(card_keys::table.filter(card_keys::card_id.eq(&card.id)))
                    .execute(self.conn)?;
            }
        }
        let tags_changed = self.write_card_tags(&card.id, &card.tags, card.updated_at)?;
        diesel::delete(sync_wanted::table.filter(sync_wanted::card_id.eq(&card.id)))
            .execute(self.conn)?;
        for blob in &card.blobs {
            if !self.link_blob(blob, &card.id)? {
                diesel::insert_or_ignore_into(sync_wanted::table)
                    .values((
                        sync_wanted::blob_id.eq(blob),
                        sync_wanted::card_id.eq(&card.id),
                    ))
                    .execute(self.conn)?;
            }
        }
        // Not always: finding a card in the search index goes through all of it.
        if tags_changed {
            crate::tags::refresh_fts_tags(self.conn, &card.id)?;
        }
        Ok(hid_text)
    }

    /// Keep the replaced text in the history, or drop the history the new protection makes
    /// unreadable or unsafe, as [`Database::set_card_lock`] does. Returns whether readable
    /// text is about to be replaced by its encrypted form.
    fn keep_history(&mut self, old: &CardRow, new: &SyncCard, encrypted: bool) -> DbResult<bool> {
        let was_encrypted = old.lock_mode == LockMode::Encrypted.as_str();
        let key_of = |payload: Option<&str>| -> DbResult<Option<String>> {
            Ok(parse_payload(payload)?.map(|p| p.key_id))
        };
        let same_key = !was_encrypted
            || !encrypted
            || key_of(old.encrypted.as_deref())? == key_of(new.encrypted.as_deref())?;
        let revisions = card_revisions::table.filter(card_revisions::card_id.eq(&old.id));
        if encrypted && !was_encrypted {
            diesel::delete(revisions).execute(self.conn)?;
            let keep: Vec<&str> = new.blobs.iter().map(String::as_str).collect();
            crate::blobs::unlink_card_blobs(self.conn, &old.id, &keep)?;
            return Ok(true);
        }
        if was_encrypted && (!encrypted || !same_key) {
            diesel::delete(revisions.filter(card_revisions::encrypted.is_not_null()))
                .execute(self.conn)?;
            // Other people's wrapped keys open the old card key only.
            diesel::delete(card_keys::table.filter(card_keys::card_id.eq(&old.id)))
                .execute(self.conn)?;
            return Ok(false);
        }
        let changed = old.title != new.title
            || old.content != new.content
            || old.encrypted.as_deref() != new.encrypted.as_deref();
        if changed {
            diesel::insert_into(card_revisions::table)
                .values(&RevisionRow {
                    id: RevisionId::new().to_string(),
                    card_id: old.id.clone(),
                    title: old.title.clone(),
                    content: old.content.clone(),
                    encrypted: old.encrypted.clone(),
                    created_at: now_millis(),
                    author_id: old.updated_by.clone(),
                })
                .execute(self.conn)?;
            let stale: Vec<String> = revisions
                .order((card_revisions::created_at.desc(), card_revisions::id.desc()))
                .offset(KEPT_REVISIONS)
                .limit(i64::MAX)
                .select(card_revisions::id)
                .load(self.conn)?;
            diesel::delete(card_revisions::table.filter(card_revisions::id.eq_any(stale)))
                .execute(self.conn)?;
        }
        Ok(false)
    }

    /// Returns whether any link changed.
    fn write_card_tags(
        &mut self,
        card: &str,
        wanted: &BTreeSet<String>,
        now: i64,
    ) -> DbResult<bool> {
        let live: Vec<String> = tags::table
            .filter(tags::id.eq_any(wanted))
            .filter(tags::deleted_at.is_null())
            .select(tags::id)
            .load(self.conn)?;
        let mut changed = diesel::update(
            card_tags::table
                .filter(card_tags::card_id.eq(card))
                .filter(card_tags::tag_id.ne_all(&live))
                .filter(card_tags::deleted_at.is_null()),
        )
        .set((
            card_tags::deleted_at.eq(now),
            card_tags::updated_at.eq(now),
            card_tags::rev.eq(card_tags::rev + 1),
        ))
        .execute(self.conn)?;
        for tag in &live {
            changed += diesel::sql_query(
                "INSERT INTO card_tags (card_id, tag_id, created_at, updated_at, rev)
                 VALUES (?1, ?2, ?3, ?3, 1)
                 ON CONFLICT (card_id, tag_id) DO UPDATE
                 SET deleted_at = NULL, updated_at = ?3, rev = rev + 1
                 WHERE deleted_at IS NOT NULL",
            )
            .bind::<diesel::sql_types::Text, _>(card)
            .bind::<diesel::sql_types::Text, _>(tag)
            .bind::<diesel::sql_types::BigInt, _>(now)
            .execute(self.conn)?;
        }
        Ok(changed > 0)
    }

    /// Remove a card another device purged, with its history and unused attachments.
    pub fn purge_card(&mut self, id: &str) -> DbResult<()> {
        diesel::delete(cards::table.find(id)).execute(self.conn)?;
        diesel::delete(sync_wanted::table.filter(sync_wanted::card_id.eq(id)))
            .execute(self.conn)?;
        crate::cards::scrub_activity(self.conn, &[id.to_owned()])?;
        crate::blobs::gc(self.conn)?;
        Ok(())
    }

    // ── tags ─────────────────────────────────────────────────────────────────

    /// A tag of `owner`, deleted or not.
    pub fn tag(&mut self, owner: UserId, id: &str) -> DbResult<Option<SyncTag>> {
        let row: Option<TagRow> = tags::table
            .find(id)
            .filter(tags::owner_id.eq(owner.to_string()))
            .select(TagRow::as_select())
            .first(self.conn)
            .optional()?;
        Ok(row.map(|r| SyncTag {
            id: r.id,
            name: r.name,
            color: r.color,
            created_at: r.created_at,
            deleted: r.deleted_at.is_some(),
        }))
    }

    /// Write tags whose names do not clash with each other, even if they swap names with
    /// rows already there.
    pub fn write_tags(&mut self, owner: UserId, list: &[SyncTag]) -> DbResult<()> {
        let owner = owner.to_string();
        let now = now_millis();
        // Free the names first: the unique index is checked row by row.
        for tag in list {
            diesel::update(tags::table.find(&tag.id))
                .set(tags::name.eq(&tag.id))
                .execute(self.conn)?;
        }
        for tag in list {
            let deleted_at = tag.deleted.then_some(now);
            let row = TagRow {
                id: tag.id.clone(),
                owner_id: owner.clone(),
                name: tag.name.clone(),
                color: tag.color.clone(),
                created_at: tag.created_at,
                updated_at: now,
                deleted_at,
                rev: 1,
            };
            diesel::insert_into(tags::table)
                .values(&row)
                .on_conflict(tags::id)
                .do_update()
                .set((
                    tags::name.eq(&tag.name),
                    tags::color.eq(&tag.color),
                    tags::updated_at.eq(now),
                    tags::deleted_at.eq(deleted_at),
                    tags::rev.eq(tags::rev + 1),
                ))
                .execute(self.conn)?;
            for card in crate::tags::cards_with_tag(self.conn, &tag.id)? {
                crate::tags::refresh_fts_tags(self.conn, &card)?;
            }
        }
        Ok(())
    }

    /// [`Database::update_card_content`] in this transaction.
    pub fn update_card_content(
        &mut self,
        actor: &Actor,
        id: CardId,
        update: ContentUpdate,
        keep_revisions: u32,
        snapshot_every_ms: i64,
    ) -> DbResult<Card> {
        crate::cards::write_content(
            self.conn,
            actor,
            id,
            update,
            keep_revisions,
            snapshot_every_ms,
        )
    }

    // ── user ─────────────────────────────────────────────────────────────────

    /// The keys of a user. Without a separate lock password, the hash is the sign-in one:
    /// it is the password that seals the secret key.
    pub fn user_keys(&mut self, user: UserId) -> DbResult<SyncUserKeys> {
        let (lock, sign_in, public_key, secret_key): (
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
        ) = users::table
            .find(user.to_string())
            .select((
                users::lock_hash,
                users::password_hash,
                users::public_key,
                users::secret_key,
            ))
            .first(self.conn)?;
        Ok(SyncUserKeys {
            lock_hash: lock.or(sign_in),
            public_key,
            secret_key,
        })
    }

    /// Write the keys of a user. The sign-in password is never touched.
    pub fn write_user_keys(&mut self, user: UserId, keys: &SyncUserKeys) -> DbResult<()> {
        if self.user_keys(user)? == *keys {
            return Ok(());
        }
        diesel::update(users::table.find(user.to_string()))
            .set((
                users::lock_hash.eq(&keys.lock_hash),
                users::public_key.eq(&keys.public_key),
                users::secret_key.eq(&keys.secret_key),
                users::updated_at.eq(now_millis()),
                users::rev.eq(users::rev + 1),
            ))
            .execute(self.conn)?;
        Ok(())
    }

    /// Whether the user has no cards (not even in the recycle bin) and no tags.
    pub fn is_empty(&mut self, user: UserId) -> DbResult<bool> {
        let user = user.to_string();
        let cards: i64 = cards::table
            .filter(cards::owner_id.eq(&user))
            .count()
            .get_result(self.conn)?;
        let tags: i64 = tags::table
            .filter(tags::owner_id.eq(&user))
            .filter(tags::deleted_at.is_null())
            .count()
            .get_result(self.conn)?;
        Ok(cards == 0 && tags == 0)
    }

    /// Give a user the id they have on their other devices: their secret key is bound to it.
    /// Fails if another account here already uses that id.
    pub fn adopt_user_id(&mut self, from: UserId, to: UserId) -> DbResult<()> {
        if from == to {
            return Ok(());
        }
        let (from, to) = (from.to_string(), to.to_string());
        // Rows that point at the user change after it.
        diesel::sql_query("PRAGMA defer_foreign_keys = ON").execute(self.conn)?;
        let n = diesel::update(users::table.find(&from))
            .set(users::id.eq(&to))
            .execute(self.conn)?;
        if n == 0 {
            return Err(diesel::result::Error::NotFound.into());
        }
        diesel::update(tags::table.filter(tags::owner_id.eq(&from)))
            .set(tags::owner_id.eq(&to))
            .execute(self.conn)?;
        diesel::update(cards::table.filter(cards::owner_id.eq(&from)))
            .set(cards::owner_id.eq(&to))
            .execute(self.conn)?;
        diesel::update(cards::table.filter(cards::updated_by.eq(&from)))
            .set(cards::updated_by.eq(&to))
            .execute(self.conn)?;
        diesel::update(card_revisions::table.filter(card_revisions::author_id.eq(&from)))
            .set(card_revisions::author_id.eq(&to))
            .execute(self.conn)?;
        diesel::update(card_shares::table.filter(card_shares::user_id.eq(&from)))
            .set(card_shares::user_id.eq(&to))
            .execute(self.conn)?;
        diesel::update(card_keys::table.filter(card_keys::user_id.eq(&from)))
            .set(card_keys::user_id.eq(&to))
            .execute(self.conn)?;
        diesel::update(api_keys::table.filter(api_keys::user_id.eq(&from)))
            .set(api_keys::user_id.eq(&to))
            .execute(self.conn)?;
        diesel::update(activity::table.filter(activity::actor_id.eq(&from)))
            .set(activity::actor_id.eq(&to))
            .execute(self.conn)?;
        diesel::update(activity::table.filter(activity::on_behalf_of.eq(&from)))
            .set(activity::on_behalf_of.eq(&to))
            .execute(self.conn)?;
        Ok(())
    }

    // ── attachments ──────────────────────────────────────────────────────────

    /// An attachment's type, name and bytes.
    pub fn blob(&mut self, id: &str) -> DbResult<Option<SyncBlob>> {
        Ok(blobs::table
            .find(id)
            .select((blobs::mime, blobs::file_name, blobs::data))
            .first(self.conn)
            .optional()?)
    }

    /// Attachments of the user's cards that are here.
    pub fn owned_blobs(&mut self, owner: UserId) -> DbResult<Vec<String>> {
        Ok(card_blobs::table
            .inner_join(cards::table)
            .filter(cards::owner_id.eq(owner.to_string()))
            .select(card_blobs::blob_id)
            .distinct()
            .load(self.conn)?)
    }

    /// Whether any card or version waiting for a decision uses an attachment.
    pub fn blob_in_use(&mut self, id: &str) -> DbResult<bool> {
        let linked: i64 = card_blobs::table
            .filter(card_blobs::blob_id.eq(id))
            .count()
            .get_result(self.conn)?;
        Ok(linked > 0 || !self.cards_mentioning(id)?.is_empty())
    }

    /// Attachments that have not arrived.
    pub fn wanted_blobs(&mut self) -> DbResult<Vec<String>> {
        Ok(sync_wanted::table
            .select(sync_wanted::blob_id)
            .distinct()
            .order(sync_wanted::blob_id.asc())
            .load(self.conn)?)
    }

    /// Store an attachment that arrived and link it to the cards waiting for it. Returns
    /// those cards.
    pub fn receive_blob(&mut self, id: &str, blob: &SyncBlob) -> DbResult<Vec<String>> {
        let (mime, file_name, data) = blob;
        diesel::insert_or_ignore_into(blobs::table)
            .values((
                blobs::id.eq(id),
                blobs::mime.eq(mime),
                blobs::size.eq(i64::try_from(data.len()).unwrap_or(i64::MAX)),
                blobs::file_name.eq(file_name),
                blobs::data.eq(data),
                blobs::created_at.eq(now_millis()),
            ))
            .execute(self.conn)?;
        let waiting: Vec<String> = sync_wanted::table
            .filter(sync_wanted::blob_id.eq(id))
            .select(sync_wanted::card_id)
            .load(self.conn)?;
        for card in &waiting {
            self.link_blob(id, card)?;
        }
        diesel::delete(sync_wanted::table.filter(sync_wanted::blob_id.eq(id)))
            .execute(self.conn)?;
        Ok(waiting)
    }

    /// Link an attachment to a card; `false` if its bytes are not here.
    fn link_blob(&mut self, blob: &str, card: &str) -> DbResult<bool> {
        let here: i64 = blobs::table
            .filter(blobs::id.eq(blob))
            .count()
            .get_result(self.conn)?;
        if here > 0 {
            diesel::insert_or_ignore_into(card_blobs::table)
                .values((card_blobs::card_id.eq(card), card_blobs::blob_id.eq(blob)))
                .execute(self.conn)?;
        }
        Ok(here > 0)
    }
}

#[cfg(test)]
mod tests {
    use notechest_core::NewCard;

    use super::*;
    use crate::test_util::*;

    fn tx<T>(db: &Database, f: impl FnOnce(&mut SyncTx<'_>) -> DbResult<T>) -> T {
        db.sync_tx(f).unwrap()
    }

    fn new_card(db: &Database, user: UserId) -> CardId {
        let new = NewCard {
            title: "a".into(),
            content: "{}".into(),
            plain_text: "a".into(),
            lock_mode: LockMode::None,
        };
        db.create_card(&Actor::user(user), new).unwrap().id
    }

    #[test]
    fn changes_are_recorded_only_with_a_vault_and_never_get_in_the_way() {
        let (db, user) = db_with_user();
        let me = Actor::user(user.id);
        let card = new_card(&db, user.id);
        let tag = db.create_tag(user.id, "t", "#000000").unwrap().id;
        assert!(tx(&db, |t| t.dirty()).is_empty());

        tx(&db, |t| t.set_meta("vault", "x"));
        // Repeated writes hit a mark that is already there, some from an upsert, whose
        // conflict clause would override the one in a trigger.
        for tags in [&[tag][..], &[], &[tag]] {
            db.set_card_tags(&me, card, tags).unwrap();
            db.set_card_pinned(&me, card, !tags.is_empty()).unwrap();
        }
        let key = |kind: &str, id: String| (kind.to_owned(), id);
        assert_eq!(tx(&db, |t| t.dirty()), [key("card", card.to_string())]);
        db.update_tag(user.id, tag, "u", "#000000").unwrap();
        db.set_lock_hash(user.id, Some("h")).unwrap();
        db.delete_card(&me, card).unwrap();
        db.purge_card(&me, card).unwrap();
        assert_eq!(
            tx(&db, |t| t.dirty()),
            [
                key("user", user.id.to_string()),
                key("tag", tag.to_string()),
                key("card", card.to_string()),
            ]
        );
        tx(&db, |t| t.reset());
        new_card(&db, user.id);
        assert!(tx(&db, |t| t.dirty()).is_empty());
    }

    #[test]
    fn an_error_of_the_caller_rolls_back() {
        let (db, _) = db_with_user();
        let result: DbResult<()> = db.sync_tx(|t| {
            t.set_meta("a", "1")?;
            Err(DbError::Corrupt("stop".into()))
        });
        assert!(matches!(result, Err(DbError::Corrupt(_))));
        assert_eq!(tx(&db, |t| t.meta("a")), None);
    }

    #[test]
    fn a_user_takes_another_id_with_everything_they_have() {
        let (db, user) = db_with_user();
        let card = new_card(&db, user.id);
        let tag = db.create_tag(user.id, "t", "#000000").unwrap().id;
        db.set_card_tags(&Actor::user(user.id), card, &[tag])
            .unwrap();
        let new = UserId::new();
        tx(&db, |t| t.adopt_user_id(user.id, new));
        assert_eq!(db.card(card).unwrap().owner_id, new);
        assert_eq!(db.list_tags(new).unwrap().len(), 1);
        assert!(db.user(user.id).is_err());
        let taken = db.create_user("bob", "Bob", None, false).unwrap().id;
        assert!(db.sync_tx(|t| t.adopt_user_id(new, taken)).is_err());
        assert_eq!(db.card(card).unwrap().owner_id, new);
    }

    #[test]
    fn tags_can_swap_names() {
        let (db, user) = db_with_user();
        let a = db.create_tag(user.id, "a", "#000000").unwrap().id;
        let b = db.create_tag(user.id, "b", "#000000").unwrap().id;
        tx(&db, |t| {
            let mut first = t.tag(user.id, &a.to_string())?.unwrap();
            let mut second = t.tag(user.id, &b.to_string())?.unwrap();
            std::mem::swap(&mut first.name, &mut second.name);
            t.write_tags(user.id, &[first, second])
        });
        let names: Vec<_> = db.list_tags(user.id).unwrap();
        assert_eq!(names.iter().find(|t| t.id == a).unwrap().name, "b");
    }
}
