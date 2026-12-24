//! Making a restored backup the current version everywhere.
//!
//! Syncing after restoring a backup brings back everything written since, which is what most
//! people want after losing a disk. Whoever restores to undo a mistake wants the opposite.

use std::collections::BTreeMap;

use notechest_db::{SyncCard, SyncTag, SyncUserKeys};
use serde::{Deserialize, Serialize};

use crate::engine::Engine;
use crate::error::SyncResult;
use crate::session::{self, Session, load};
use crate::state::CardState;

/// `sync_meta` key: `null` when asked for, then the [`Copy`].
const RESTORING: &str = "restoring";

/// The collection to go back to.
#[derive(Serialize, Deserialize)]
struct Copy {
    cards: Vec<SyncCard>,
    tags: Vec<SyncTag>,
    keys: SyncUserKeys,
}

impl Engine {
    /// The next round makes what this collection has now current on every device: other
    /// texts are replaced, and cards it does not have go to the recycle bin.
    pub fn make_current(&self) -> SyncResult<()> {
        Ok(self.db.sync_tx(|tx| tx.set_meta(RESTORING, "null"))?)
    }

    /// Copy the collection before the round replaces it. Returns whether
    /// [`Self::finish_restoring`] has to follow; the copy survives an interruption.
    pub(crate) fn start_restoring(&self) -> SyncResult<bool> {
        session::run(&self.db, |s| {
            let Some(copy) = load::<Option<Copy>>(s.tx, RESTORING)? else {
                return Ok(false);
            };
            if copy.is_none() {
                let (cards, tags) = s.tx.owned_ids(s.user)?;
                let mut copy = Copy {
                    cards: Vec::new(),
                    tags: Vec::new(),
                    keys: s.tx.user_keys(s.user)?,
                };
                for id in cards {
                    copy.cards.extend(s.tx.card(s.user, &id)?);
                }
                for id in tags {
                    copy.tags.extend(s.tx.tag(s.user, &id)?);
                }
                s.tx.set_meta(RESTORING, &serde_json::to_string(&copy)?)?;
            }
            Ok(true)
        })
    }

    /// Go back to the copy, as changes made now.
    pub(crate) fn finish_restoring(&self) -> SyncResult<()> {
        session::run(&self.db, |s| {
            let Some(Some(copy)) = load::<Option<Copy>>(s.tx, RESTORING)? else {
                return Ok(());
            };
            s.go_back_to(copy)?;
            Ok(s.tx.delete_meta(RESTORING)?)
        })
    }
}

impl Session<'_, '_> {
    fn go_back_to(&mut self, copy: Copy) -> SyncResult<()> {
        let now = notechest_core::now_millis();
        let old: BTreeMap<String, SyncCard> =
            copy.cards.into_iter().map(|c| (c.id.clone(), c)).collect();
        let (cards, tags) = self.tx.owned_ids(self.user)?;
        // Newer tags first: one may have the name of an old one.
        let mut newer = Vec::new();
        for id in tags {
            if !copy.tags.iter().any(|t| t.id == id)
                && let Some(tag) = self.tx.tag(self.user, &id)?.filter(|t| !t.deleted)
            {
                newer.push(SyncTag {
                    deleted: true,
                    ..tag
                });
            }
        }
        self.tx.write_tags(self.user, &newer)?;
        self.capture()?;
        self.tx.write_tags(self.user, &copy.tags)?;
        self.tx.write_user_keys(self.user, &copy.keys)?;
        self.capture()?;

        for id in cards.iter().filter(|id| !old.contains_key(*id)) {
            if let Some(mut card) = self
                .tx
                .card(self.user, id)?
                .filter(|c| c.deleted_at.is_none())
            {
                card.deleted_at = Some(now);
                card.updated_at = now;
                self.tx.write_card(self.user, &card)?;
            }
        }
        for (id, card) in &old {
            let same = self.tx.card(self.user, id)?.is_some_and(|row| {
                let row = SyncCard {
                    created_at: card.created_at,
                    updated_at: card.updated_at,
                    blobs: card.blobs.clone(),
                    ..row
                };
                row == *card
            });
            if !same {
                let card = SyncCard {
                    updated_at: now,
                    ..card.clone()
                };
                self.tx.write_card(self.user, &card)?;
            }
        }
        self.capture()?;

        // The other versions of the cards were replaced too.
        for (id, card) in &old {
            let Some(state) = self.card_state(id)? else {
                continue;
            };
            if state.versions.len() > 1 {
                let i = position(&state, card);
                self.choose(id, state, i)?;
            }
        }
        Ok(())
    }
}

/// The version with the text of `card`.
fn position(state: &CardState, card: &SyncCard) -> usize {
    let hash = session::body_of(card).hash();
    state
        .versions
        .iter()
        .position(|v| v.hash == hash)
        .or(state.shown_index())
        .unwrap_or_default()
}
