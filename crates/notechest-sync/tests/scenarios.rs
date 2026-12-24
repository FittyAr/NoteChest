//! Situations with a name, through real folders.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::fs;
use std::path::Path;

use common::{Device, OWNER, empty_db, give_keys, owner_db};
use notechest_core::{Actor, Card, CardId, LockMode, NewCard};
use notechest_db::{ContentUpdate, Database};
use notechest_sync::{Engine, FolderStore, RecoveryPhrase, Report, Resolution, Seen, SyncError};

struct Home {
    folder: tempfile::TempDir,
    store: FolderStore,
    phrase: RecoveryPhrase,
}

const S: &str = "folder";

/// A vault in a folder, with the first device.
fn first() -> (Home, Device) {
    let folder = tempfile::tempdir().unwrap();
    let store = FolderStore::new(folder.path());
    let db = owner_db();
    give_keys(&db);
    let phrase = RecoveryPhrase::generate().unwrap();
    let engine = Engine::create(&db, OWNER.id, S, &store, &phrase).unwrap();
    let home = Home {
        folder,
        store,
        phrase,
    };
    (home, Device { db, engine })
}

impl Home {
    fn join(&self) -> Device {
        let (db, user) = empty_db();
        let engine = Engine::join(&db, user, S, &self.store, &self.phrase, &[]).unwrap();
        Device { db, engine }
    }

    fn sync(&self, device: &Device) -> Report {
        device.engine.sync(S, &self.store).unwrap()
    }

    /// Back and forth until everybody has everything.
    fn settle(&self, devices: &[&Device]) {
        for _ in 0..3 {
            for device in devices {
                self.sync(device);
            }
        }
        for device in devices {
            assert_eq!(device.view(), devices[0].view());
            device.check_content();
        }
    }

    fn files(&self, folder: &str) -> Vec<std::path::PathBuf> {
        fs::read_dir(self.folder.path().join(folder))
            .map(|d| d.map(|e| e.unwrap().path()).collect())
            .unwrap_or_default()
    }
}

/// Bytes anywhere under a folder.
fn contains(folder: &Path, needle: &str) -> bool {
    fs::read_dir(folder).unwrap().any(|entry| {
        let path = entry.unwrap().path();
        if path.is_dir() {
            return contains(&path, needle);
        }
        let name = path.to_string_lossy().contains(needle);
        // SQLite's index of its log and the lock of the process: no content, and locked on
        // Windows while in use.
        let path_text = path.to_string_lossy();
        if path_text.ends_with("-shm") || path_text.ends_with("lock") {
            return name;
        }
        let data = fs::read(&path).unwrap();
        name || data.windows(needle.len()).any(|w| w == needle.as_bytes())
    })
}

#[test]
fn a_new_device_gets_everything_and_the_folder_shows_nothing() {
    let (home, a) = first();
    let plain = a.create("Groceries");
    a.edit(plain, "Groceries", Some(b"a picture"));
    let tag = a.tag("House");
    a.set_tags(plain, &[tag]);
    a.pin(plain, true);
    let secret = a.create("Bank");
    a.encrypt(secret);
    a.trash(a.create("Old"));
    home.sync(&a);

    let b = home.join();
    let report = home.sync(&b);
    assert_eq!((report.received, report.missing_attachments), (1, 0));
    assert_eq!(b.view(), a.view());
    b.check_content();
    assert_eq!(b.cards().len(), 3);
    let info = Engine::info(&b.db).unwrap().unwrap();
    assert_eq!(info.user, OWNER.id, "the secret key is bound to the user");
    let user = b.db.user(OWNER.id).unwrap();
    assert_eq!(user.public_key.as_ref(), Some(&OWNER.public));

    for needle in [
        "Groceries",
        "House",
        "Bank",
        "a picture",
        &plain.to_string(),
    ] {
        assert!(!contains(home.folder.path(), needle), "{needle}");
    }
    // The id of an attachment is the hash of its bytes, which anyone could compute.
    let blob = blake3::hash(b"a picture").to_hex().to_string();
    assert!(!contains(home.folder.path(), &blob));
}

#[test]
fn a_round_without_changes_writes_nothing() {
    let (home, a) = first();
    a.create("x");
    let b = home.join();
    home.settle(&[&a, &b]);
    let before = home.files("changes");
    assert_eq!(home.sync(&a), Report::default());
    assert_eq!(home.sync(&b), Report::default());
    assert_eq!(home.files("changes"), before);
}

#[test]
fn the_history_keeps_what_another_device_replaced() {
    let (home, a) = first();
    let card = a.create("one");
    let b = home.join();
    home.settle(&[&a, &b]);
    a.edit(card, "two", None);
    home.settle(&[&a, &b]);
    let history = b.db.card_revisions(card).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].title, "one");
}

#[test]
fn opposite_decisions_about_a_conflict_do_not_lose_the_text() {
    let (home, a) = first();
    let card = a.create("base");
    let b = home.join();
    home.settle(&[&a, &b]);
    a.edit(card, "from a", None);
    b.edit(card, "from b", None);
    home.settle(&[&a, &b]);
    let conflict = a.engine.conflicts().unwrap().remove(0);
    let id = &conflict.card;
    a.engine.resolve(id, Resolution::Keep).unwrap();
    let other = conflict.others[0].id;
    b.engine.resolve(id, Resolution::Use(other)).unwrap();
    home.settle(&[&a, &b]);
    let both = ["from a", "from b"].map(String::from).into();
    assert_eq!(a.reachable(), both);
    // And agreeing closes it everywhere.
    a.engine.resolve(id, Resolution::KeepBoth).unwrap();
    home.settle(&[&a, &b]);
    assert!(b.engine.conflicts().unwrap().is_empty());
    assert_eq!(b.titles(), ["from a", "from b"]);
    let gone = a.engine.resolve(id, Resolution::Use(other));
    assert!(matches!(gone, Err(SyncError::NoSuchVersion)));
}

#[test]
fn encrypting_a_card_removes_its_text_from_the_other_devices() {
    let (home, a) = first();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("b.db");
    let db = Database::open(&path, None).unwrap();
    let user = db.create_user("me", "Me", None, true).unwrap().id;
    let engine = Engine::join(&db, user, S, &home.store, &home.phrase, &[]).unwrap();
    let b = Device { db, engine };

    let card = a.create("t1");
    a.edit(card, "zebra-crossing", Some(b"private picture"));
    home.settle(&[&a, &b]);
    b.edit(card, "giraffe-neck", None);
    a.edit(card, "zebra-crossing", None);
    a.encrypt(card);
    home.settle(&[&a, &b]);
    assert_eq!(
        b.card(card).unwrap().lock_mode,
        LockMode::Encrypted.as_str()
    );
    assert!(b.db.card_revisions(card).unwrap().is_empty());
    let conflict = b.engine.conflicts().unwrap().remove(0);
    let locked = b.engine.resolve(&conflict.card, Resolution::KeepBoth);
    assert!(matches!(locked, Err(SyncError::Locked)));
    // Titles are not encrypted, by design; the document and the picture are.
    for needle in ["\"text\":\"giraffe", "\"text\":\"zebra", "private picture"] {
        assert!(!contains(dir.path(), needle), "{needle}");
    }
}

#[test]
fn a_purged_card_leaves_the_folder_and_does_not_come_back() {
    let (home, mut a) = first();
    a.engine = a.engine.keep_unused_attachments(0);
    let card = a.create("bye");
    a.edit(card, "bye", Some(b"picture"));
    a.create("stays");
    let mut b = home.join();
    b.engine = b.engine.keep_unused_attachments(0);
    home.settle(&[&a, &b]);
    assert_eq!(home.files("blobs").len(), 1);
    let old = home.files("changes");
    a.trash(card);
    a.purge(card);
    home.settle(&[&a, &b]);
    assert_eq!(b.titles(), ["stays"]);
    assert!(home.files("blobs").is_empty());
    let now = home.files("changes");
    assert!(old.iter().all(|f| !now.contains(f)), "{old:?} {now:?}");
    assert_eq!(home.join().titles(), Vec::<String>::new());
    let c = home.join();
    home.sync(&c);
    assert_eq!(c.titles(), ["stays"]);
}

#[test]
fn a_restored_backup_recovers_what_was_already_sent() {
    let (home, a) = first();
    let card = a.create("monday");
    home.sync(&a);
    let dir = tempfile::tempdir().unwrap();
    let backup = a.db.backup(dir.path()).unwrap();
    a.edit(card, "tuesday", None);
    a.create("new on tuesday");
    home.sync(&a);
    let key = a.engine.key().clone();
    drop(a);

    let db = Database::open(&backup, None).unwrap();
    let engine = Engine::open(&db, key).unwrap();
    let restored = Device { db, engine };
    restored.create("after restoring");
    let report = home.sync(&restored);
    assert!(report.was_cloned);
    assert_eq!(
        restored.titles(),
        ["after restoring", "new on tuesday", "tuesday"]
    );
    assert!(restored.engine.conflicts().unwrap().is_empty());
}

#[test]
fn damaged_files_are_reported_and_do_not_stop_the_rest() {
    let (home, a) = first();
    a.create("one");
    home.sync(&a);
    let file = home.files("changes").remove(0);
    a.create("two");
    home.sync(&a);
    let good = fs::read(&file).unwrap();
    let mut bad = good.clone();
    let last = bad.len() - 1;
    bad[last] ^= 1;
    fs::write(&file, &bad).unwrap();
    let copy = format!("{}.sync-conflict-1", file.display());
    fs::write(&copy, b"another tool's file").unwrap();

    let b = home.join();
    assert_eq!(home.sync(&b).unreadable, 1);
    assert_eq!(b.titles(), ["two"]);
    fs::remove_file(&file).unwrap();
    assert_eq!(home.sync(&b).missing, 1);
    fs::write(&file, &good).unwrap();
    let report = home.sync(&b);
    assert_eq!((report.unreadable, report.missing), (0, 0));
    assert_eq!(b.titles(), ["one", "two"]);
    assert!(Path::new(&copy).exists(), "not ours to touch");
}

#[test]
fn a_vault_is_never_started_over_or_mixed_up() {
    let (home, a) = first();
    a.create("x");
    home.sync(&a);
    let err = |r: Result<Report, SyncError>| r.unwrap_err();
    let empty = tempfile::tempdir().unwrap();
    // A drive that is not mounted leaves an empty folder, or none.
    let unmounted = FolderStore::new(empty.path());
    assert!(matches!(
        err(a.engine.sync(S, &unmounted)),
        SyncError::NoVault
    ));
    assert_eq!(fs::read_dir(empty.path()).unwrap().count(), 0);
    let gone = FolderStore::new(empty.path().join("usb"));
    assert!(matches!(err(a.engine.sync(S, &gone)), SyncError::Io(_)));

    let (other, _) = first();
    assert!(matches!(
        err(a.engine.sync(S, &other.store)),
        SyncError::OtherVault
    ));
    assert!(matches!(
        a.engine.add_store("two", &other.store),
        Err(SyncError::OtherVault)
    ));
    let (db, user) = empty_db();
    assert!(matches!(
        Engine::create(&db, user, S, &home.store, &home.phrase),
        Err(SyncError::VaultExists)
    ));
    let wrong = Engine::join(&db, user, S, &home.store, &other.phrase, &[]);
    assert!(matches!(wrong, Err(SyncError::WrongPhrase)));
    assert!(Engine::info(&db).unwrap().is_none());
    // Only an empty collection can join: its cards have another owner.
    db.create_tag(user, "mine", "#000000").unwrap();
    let full = Engine::join(&db, user, S, &home.store, &home.phrase, &[]);
    assert!(matches!(full, Err(SyncError::NotEmpty)));
    assert!(Engine::info(&db).unwrap().is_none());
    assert_eq!(db.list_tags(user).unwrap().len(), 1);
}

#[test]
fn the_welcome_card_does_not_stop_a_new_device_from_joining() {
    let (home, a) = first();
    a.create("x");
    home.sync(&a);
    let (db, user) = empty_db();
    let actor = Actor::user(user);
    let welcome = db.create_card(&actor, NewCard::default()).unwrap().id;
    let tag = db.create_tag(user, "mine", "#000000").unwrap();
    // Refused for another reason: nothing is removed.
    let full = Engine::join(&db, user, S, &home.store, &home.phrase, &[welcome]);
    assert!(matches!(full, Err(SyncError::NotEmpty)));
    assert!(db.card(welcome).is_ok());
    db.delete_tag(user, tag.id).unwrap();
    let engine = Engine::join(&db, user, S, &home.store, &home.phrase, &[welcome]).unwrap();
    let b = Device { db, engine };
    home.sync(&b);
    assert_eq!(b.titles(), ["x"]);
}

#[test]
fn a_second_store_can_take_over_from_the_first() {
    let (home, a) = first();
    a.create("x");
    home.sync(&a);
    let second = tempfile::tempdir().unwrap();
    let store = FolderStore::new(second.path());
    a.engine.add_store("two", &store).unwrap();
    a.engine.sync("two", &store).unwrap();
    let (db, user) = empty_db();
    let engine = Engine::join(&db, user, "two", &store, &home.phrase, &[]).unwrap();
    let b = Device { db, engine };
    b.engine.sync("two", &store).unwrap();
    assert_eq!(b.titles(), ["x"]);
}

#[test]
fn leaving_keeps_the_cards_and_stops_recording() {
    let (home, a) = first();
    a.create("x");
    home.sync(&a);
    let Device { db, engine } = a;
    engine.clone().leave().unwrap();
    assert!(Engine::info(&db).unwrap().is_none());
    assert!(matches!(
        engine.sync(S, &home.store),
        Err(SyncError::NotSetUp)
    ));
    let a = Device { db, engine };
    let card = a.create("y");
    assert!(a.card(card).is_some());
    let dirty =
        a.db.sync_tx::<_, notechest_db::DbError>(|tx| tx.dirty())
            .unwrap();
    assert!(dirty.is_empty());
}

#[test]
fn leaving_makes_a_card_of_each_version_not_chosen() {
    let (home, a) = first();
    let card = a.create("base");
    let b = home.join();
    home.settle(&[&a, &b]);
    a.edit(card, "from a", None);
    b.edit(card, "from b", Some(b"picture"));
    home.settle(&[&a, &b]);
    assert_eq!(a.engine.conflicts().unwrap().len(), 1);
    a.engine.clone().leave().unwrap();
    let titles = |device: &Device| {
        let cards = device.db.list_cards(OWNER.id, &Default::default());
        let mut titles: Vec<_> = cards.unwrap().into_iter().map(|c| c.title).collect();
        titles.sort();
        titles
    };
    assert_eq!(titles(&a), ["from a", "from b"]);
    // Nothing was decided for the others.
    home.sync(&b);
    assert_eq!(b.engine.conflicts().unwrap().len(), 1);
}

#[test]
fn many_small_changes_do_not_pile_up_files() {
    let (home, a) = first();
    let cards: Vec<_> = (0..40).map(|i| a.create(&format!("card {i}"))).collect();
    home.sync(&a);
    for (i, card) in cards.iter().enumerate() {
        a.edit(*card, &format!("edited {i}"), None);
        home.sync(&a);
    }
    home.sync(&a);
    let files = home.files("changes").len();
    assert!(files <= 33, "{files}");
    let b = home.join();
    home.settle(&[&a, &b]);
    assert_eq!(b.titles().len(), 40);
}

/// The card as an editor has it.
fn seen(device: &Device, card: CardId) -> Seen {
    Seen::of(&device.db.card(card).unwrap())
}

fn typed(text: &str) -> ContentUpdate {
    ContentUpdate {
        title: text.into(),
        content: format!("{{\"text\":\"{text}\"}}"),
        plain_text: text.into(),
        encrypted: None,
        blob_ids: Vec::new(),
    }
}

fn save(device: &Device, card: CardId, seen: &Seen, text: &str) -> Card {
    let me = Actor::user(OWNER.id);
    device
        .engine
        .save_card(&me, card, seen, typed(text), 10, 0)
        .unwrap()
}

#[test]
fn saving_over_a_change_that_arrived_while_typing_keeps_both() {
    let (home, a) = first();
    let card = a.create("base");
    let b = home.join();
    home.settle(&[&a, &b]);
    let before = seen(&b, card);
    a.edit(card, "from a", None);
    home.settle(&[&a, &b]);
    let saved = save(&b, card, &before, "typed in b");
    assert_eq!(saved.title, "typed in b");
    let conflict = b.engine.conflicts().unwrap().remove(0);
    assert_eq!(conflict.others[0].body.title, "from a");
    // Going on typing is an ordinary edit.
    save(&b, card, &Seen::of(&saved), "more in b");
    assert_eq!(b.engine.conflicts().unwrap()[0].others.len(), 1);
    home.settle(&[&a, &b]);
    assert_eq!(a.titles(), ["more in b"]);
    assert_eq!(a.engine.conflicts().unwrap().len(), 1);
    // The same text on both sides is not a conflict.
    let other = b.create("x");
    let before = seen(&b, other);
    save(&b, other, &before, "same");
    save(&b, other, &before, "same");
    assert_eq!(b.engine.conflicts().unwrap().len(), 1);
}

#[test]
fn a_card_discarded_while_typing_comes_back() {
    let (home, a) = first();
    let (binned, purged) = (a.create("binned"), a.create("purged"));
    let b = home.join();
    home.settle(&[&a, &b]);
    let before = (seen(&b, binned), seen(&b, purged));
    a.trash(binned);
    a.trash(purged);
    a.purge(purged);
    home.settle(&[&a, &b]);
    assert!(b.card(purged).is_none());
    save(&b, binned, &before.0, "one");
    save(&b, purged, &before.1, "two");
    home.settle(&[&a, &b]);
    assert_eq!(a.titles(), ["one", "two"]);
    assert!(a.cards().iter().all(|c| c.deleted_at.is_none()));
}

#[test]
fn a_card_encrypted_while_typing_stays_encrypted() {
    let (home, a) = first();
    let card = a.create("secret");
    let b = home.join();
    home.settle(&[&a, &b]);
    let before = seen(&b, card);
    a.encrypt(card);
    home.settle(&[&a, &b]);
    let saved = save(&b, card, &before, "typed");
    assert_eq!(saved.lock_mode, LockMode::Encrypted);
    let conflict = b.engine.conflicts().unwrap().remove(0);
    assert!(conflict.others[0].body.is_encrypted());
    home.settle(&[&a, &b]);
}

#[test]
fn a_restored_backup_can_become_the_current_version() {
    let (home, a) = first();
    let (card, gone) = (a.create("good"), a.create("purged later"));
    let tag = a.tag("tag");
    a.set_tags(card, &[tag]);
    let b = home.join();
    home.settle(&[&a, &b]);
    let dir = tempfile::tempdir().unwrap();
    let backup = a.db.backup(dir.path()).unwrap();
    b.edit(card, "a mistake", None);
    b.set_tags(card, &[]);
    b.create("a later card");
    b.trash(gone);
    b.purge(gone);
    a.edit(card, "another mistake", None);
    home.settle(&[&a, &b]);
    assert_eq!(b.engine.conflicts().unwrap().len(), 1);
    let key = a.engine.key().clone();
    drop(a);

    let db = Database::open(&backup, None).unwrap();
    let engine = Engine::open(&db, key).unwrap();
    engine.make_current().unwrap();
    let a = Device { db, engine };
    // The drive is not there yet: nothing is lost by trying.
    let gone_store = FolderStore::new(dir.path().join("no"));
    assert!(a.engine.sync(S, &gone_store).is_err());
    home.settle(&[&a, &b]);
    assert_eq!(b.engine.conflicts().unwrap(), []);
    let shown =
        |c: &notechest_db::SyncCard| (c.title.clone(), c.deleted_at.is_some(), c.tags.len());
    let mut cards: Vec<_> = b.cards().iter().map(shown).collect();
    cards.sort();
    assert_eq!(
        cards,
        [
            ("a later card".into(), true, 0),
            ("good".into(), false, 1),
            ("purged later".into(), false, 0),
        ]
    );
    // It happens once.
    b.edit(card, "after", None);
    home.settle(&[&a, &b]);
    assert_eq!(a.card(card).unwrap().title, "after");
}

#[test]
fn the_phrase_opens_a_collection_that_changed_computers() {
    let (home, a) = first();
    let (other, _) = first();
    a.create("x");
    let engine = Engine::unlock(&a.db, &home.phrase).unwrap();
    engine.sync(S, &home.store).unwrap();
    let wrong = Engine::unlock(&a.db, &other.phrase);
    assert!(matches!(wrong, Err(SyncError::WrongPhrase)));
}

#[test]
fn a_store_can_move_or_be_replaced() {
    let (home, a) = first();
    a.create("x");
    assert!(a.engine.has_news(S).unwrap());
    home.sync(&a);
    assert!(!a.engine.has_news(S).unwrap());
    let parent = tempfile::tempdir().unwrap();
    let moved = parent.path().join("moved");
    fs::rename(home.folder.path(), &moved).unwrap();
    let store = FolderStore::new(&moved);
    assert_eq!(a.engine.move_store(S, "two", &store).unwrap(), S);
    assert_eq!(a.engine.sync(S, &store).unwrap(), Report::default());

    let empty = tempfile::tempdir().unwrap();
    let store = FolderStore::new(empty.path());
    assert_eq!(a.engine.move_store(S, "two", &store).unwrap(), "two");
    a.engine.sync("two", &store).unwrap();
    let (db, user) = empty_db();
    let engine = Engine::join(&db, user, "two", &store, &home.phrase, &[]).unwrap();
    engine.sync("two", &store).unwrap();
    assert_eq!(Device { db, engine }.titles(), ["x"]);
    a.create("y");
    a.engine.sync("two", &store).unwrap();
    assert!(!a.engine.has_news("two").unwrap());
}
