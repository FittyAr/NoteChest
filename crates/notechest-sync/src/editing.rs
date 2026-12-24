//! Saving a card from an editor while other devices change it.

use notechest_core::{Actor, Card, CardId, EncryptedPayload, LockMode};
use notechest_db::{ContentUpdate, SyncCard};

use crate::engine::Engine;
use crate::error::{SyncError, SyncResult};
use crate::session::{self, Session};
use crate::state::Body;

/// The content an editor started from, to notice that a round replaced it meanwhile.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    title: String,
    content: String,
    encrypted: Option<EncryptedPayload>,
    deleted: bool,
}

impl Seen {
    /// What `card` has now.
    pub fn of(card: &Card) -> Self {
        Self {
            title: card.title.clone(),
            content: card.content.clone(),
            encrypted: card.encrypted.clone(),
            deleted: card.is_deleted(),
        }
    }

    fn is(&self, body: &Body) -> bool {
        let encrypted = body
            .encrypted
            .as_deref()
            .and_then(|json| serde_json::from_str(json).ok());
        self.title == body.title && self.content == body.content && self.encrypted == encrypted
    }
}

impl Engine {
    /// [`notechest_db::Database::update_card_content`] for a card of the synced user, written
    /// by someone who was looking at `seen`.
    ///
    /// If another device's text took its place meanwhile, both were written without knowing
    /// each other: the new one is shown and the other becomes a conflict. If the card was
    /// encrypted elsewhere, that stands, and the new text is the one set aside, encrypted. A
    /// card that was discarded elsewhere comes back.
    ///
    /// [`SyncError::Locked`]: `update` is encrypted and the card no longer is, or it is gone.
    pub fn save_card(
        &self,
        actor: &Actor,
        id: CardId,
        seen: &Seen,
        update: ContentUpdate,
        keep_revisions: u32,
        snapshot_every_ms: i64,
    ) -> SyncResult<Card> {
        session::run(&self.db, |s| {
            let key = id.to_string();
            let Some(mut row) = s.tx.card(s.user, &key)? else {
                return bring_back(s, &key, update);
            };
            let encrypted = row.lock_mode == LockMode::Encrypted.as_str();
            if encrypted && update.encrypted.is_none() {
                let at = s.clock.stamp();
                let blobs = update.blob_ids.iter().cloned().collect();
                return s.set_aside(&key, readable(update), blobs, at);
            }
            if !encrypted && update.encrypted.is_some() {
                return Err(SyncError::Locked);
            }
            let state = s.card_state(&key)?;
            let replaced = state
                .as_ref()
                .and_then(|state| state.shown())
                .filter(|v| v.text.as_ref().is_some_and(|text| !seen.is(text)))
                .cloned();
            if row.deleted_at.is_some() && !seen.deleted {
                row.deleted_at = None;
                s.tx.write_card(s.user, &row)?;
            }
            s.tx.update_card_content(actor, id, update, keep_revisions, snapshot_every_ms)?;
            s.capture()?;
            if let Some(version) = replaced
                && let Some(text) = version.text
                && s.card_state(&key)?
                    .is_some_and(|state| state.shown().is_some_and(|v| v.hash != version.hash))
            {
                s.set_aside(&key, text, version.blobs, version.at)?;
            }
            Ok(())
        })?;
        Ok(self.db.card(id)?)
    }
}

fn readable(update: ContentUpdate) -> Body {
    Body {
        title: update.title,
        content: update.content,
        plain_text: update.plain_text,
        lock_mode: LockMode::None.as_str().to_owned(),
        encrypted: None,
        owner_key: None,
    }
}

/// The card was removed for good elsewhere, without knowing this text.
fn bring_back(s: &mut Session<'_, '_>, id: &str, update: ContentUpdate) -> SyncResult<()> {
    if update.encrypted.is_some() {
        return Err(SyncError::Locked);
    }
    let state = s.card_state(id)?.ok_or(SyncError::NoSuchVersion)?;
    let card = SyncCard {
        id: id.to_owned(),
        title: update.title,
        content: update.content,
        plain_text: update.plain_text,
        lock_mode: LockMode::None.as_str().to_owned(),
        encrypted: None,
        owner_key: None,
        is_pinned: state.pinned.value,
        is_favorite: state.favorite.value,
        sort_key: state.sort_key.value,
        created_at: state.created_at,
        updated_at: notechest_core::now_millis(),
        deleted_at: None,
        tags: std::collections::BTreeSet::default(),
        blobs: update.blob_ids,
    };
    s.tx.write_card(s.user, &card)?;
    s.capture()
}
