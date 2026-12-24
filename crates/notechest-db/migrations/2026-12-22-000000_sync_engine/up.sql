-- State of the sync engine (`notechest-sync`). All of it is inert until a vault exists:
-- the triggers only record changes once `sync_meta` holds a vault id.

-- Vault id, this device's identity and clocks. Never holds the vault key.
CREATE TABLE sync_meta (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);

-- What changed since the engine last looked. Filled by triggers, so every write path is
-- covered and the mark commits (or rolls back) with the change itself.
CREATE TABLE sync_dirty (
    kind TEXT NOT NULL,
    id   TEXT NOT NULL,
    PRIMARY KEY (kind, id)
);

-- Mergeable state per card, tag and user. The row survives a purge, without content, so
-- another device cannot bring the card back. `shadow` is what the engine last wrote to (or
-- read from) the real tables, to tell which fields the user changed.
CREATE TABLE sync_entities (
    kind      TEXT NOT NULL,
    id        TEXT NOT NULL,
    state     TEXT NOT NULL,
    shadow    TEXT NOT NULL,
    conflicts BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (kind, id)
);

-- Entities each store still has to receive. `gen` grows with every change, so finishing an
-- upload does not hide an edit made meanwhile. Kind `drop` is an attachment nobody uses any
-- more, to delete from the store some time after `gen` (ms).
CREATE TABLE sync_pending (
    store TEXT NOT NULL,
    kind  TEXT NOT NULL,
    id    TEXT NOT NULL,
    gen   BIGINT NOT NULL DEFAULT 1,
    PRIMARY KEY (store, kind, id)
);

-- Change objects this device wrote. A row exists before the upload starts and stays after
-- the object is deleted: an object of ours that is not listed here was written by a copy of
-- this database. `status`: 0 = uploading, 1 = uploaded, 2 = deleted.
CREATE TABLE sync_objects (
    store   TEXT NOT NULL,
    name    TEXT NOT NULL,
    seq     BIGINT NOT NULL,
    counter BIGINT NOT NULL,
    status  BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (store, name)
);

-- What each of those objects contains. One whose entities are all in later objects is
-- superseded and can be deleted.
CREATE TABLE sync_items (
    store TEXT NOT NULL,
    name  TEXT NOT NULL,
    kind  TEXT NOT NULL,
    id    TEXT NOT NULL,
    PRIMARY KEY (store, name, kind, id)
);
CREATE INDEX sync_items_entity ON sync_items (store, kind, id);

-- Objects of other devices already merged.
CREATE TABLE sync_seen (
    store TEXT NOT NULL,
    name  TEXT NOT NULL,
    PRIMARY KEY (store, name)
);

-- Attachments a synced card uses that have not arrived.
CREATE TABLE sync_wanted (
    blob_id TEXT NOT NULL,
    card_id TEXT NOT NULL,
    PRIMARY KEY (blob_id, card_id)
);

-- `OR IGNORE` would not do in these triggers: the conflict clause of the statement that fires
-- one (an upsert, say) overrides it, and the user's own write would fail.
CREATE TRIGGER sync_cards_insert AFTER INSERT ON cards
WHEN EXISTS (SELECT 1 FROM sync_meta WHERE key = 'vault') BEGIN
    INSERT INTO sync_dirty (kind, id) SELECT 'card', NEW.id
    WHERE NOT EXISTS (SELECT 1 FROM sync_dirty WHERE kind = 'card' AND id = NEW.id);
END;
CREATE TRIGGER sync_cards_update AFTER UPDATE ON cards
WHEN EXISTS (SELECT 1 FROM sync_meta WHERE key = 'vault') BEGIN
    INSERT INTO sync_dirty (kind, id) SELECT 'card', NEW.id
    WHERE NOT EXISTS (SELECT 1 FROM sync_dirty WHERE kind = 'card' AND id = NEW.id);
END;
CREATE TRIGGER sync_cards_delete AFTER DELETE ON cards
WHEN EXISTS (SELECT 1 FROM sync_meta WHERE key = 'vault') BEGIN
    INSERT INTO sync_dirty (kind, id) SELECT 'card', OLD.id
    WHERE NOT EXISTS (SELECT 1 FROM sync_dirty WHERE kind = 'card' AND id = OLD.id);
END;

CREATE TRIGGER sync_card_tags_insert AFTER INSERT ON card_tags
WHEN EXISTS (SELECT 1 FROM sync_meta WHERE key = 'vault') BEGIN
    INSERT INTO sync_dirty (kind, id) SELECT 'card', NEW.card_id
    WHERE NOT EXISTS (SELECT 1 FROM sync_dirty WHERE kind = 'card' AND id = NEW.card_id);
END;
CREATE TRIGGER sync_card_tags_update AFTER UPDATE ON card_tags
WHEN EXISTS (SELECT 1 FROM sync_meta WHERE key = 'vault') BEGIN
    INSERT INTO sync_dirty (kind, id) SELECT 'card', NEW.card_id
    WHERE NOT EXISTS (SELECT 1 FROM sync_dirty WHERE kind = 'card' AND id = NEW.card_id);
END;

CREATE TRIGGER sync_card_keys_insert AFTER INSERT ON card_keys
WHEN EXISTS (SELECT 1 FROM sync_meta WHERE key = 'vault') BEGIN
    INSERT INTO sync_dirty (kind, id) SELECT 'card', NEW.card_id
    WHERE NOT EXISTS (SELECT 1 FROM sync_dirty WHERE kind = 'card' AND id = NEW.card_id);
END;

CREATE TRIGGER sync_tags_insert AFTER INSERT ON tags
WHEN EXISTS (SELECT 1 FROM sync_meta WHERE key = 'vault') BEGIN
    INSERT INTO sync_dirty (kind, id) SELECT 'tag', NEW.id
    WHERE NOT EXISTS (SELECT 1 FROM sync_dirty WHERE kind = 'tag' AND id = NEW.id);
END;
CREATE TRIGGER sync_tags_update AFTER UPDATE ON tags
WHEN EXISTS (SELECT 1 FROM sync_meta WHERE key = 'vault') BEGIN
    INSERT INTO sync_dirty (kind, id) SELECT 'tag', NEW.id
    WHERE NOT EXISTS (SELECT 1 FROM sync_dirty WHERE kind = 'tag' AND id = NEW.id);
END;

CREATE TRIGGER sync_users_update
AFTER UPDATE OF lock_hash, password_hash, public_key, secret_key ON users
WHEN EXISTS (SELECT 1 FROM sync_meta WHERE key = 'vault') BEGIN
    INSERT INTO sync_dirty (kind, id) SELECT 'user', NEW.id
    WHERE NOT EXISTS (SELECT 1 FROM sync_dirty WHERE kind = 'user' AND id = NEW.id);
END;
