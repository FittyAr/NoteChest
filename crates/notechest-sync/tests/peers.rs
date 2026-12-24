//! Devices that talk to each other directly.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::io;
use std::sync::Barrier;
use std::time::Duration;

use common::{Device, OWNER, Wire, empty_db, owner_db};
use notechest_db::Database;
use notechest_sync::{
    Engine, FolderStore, Link, RecoveryPhrase, Report, Store as _, SyncError, SyncResult,
};

fn first(name: &str) -> Device {
    let db = owner_db();
    let engine = Engine::start(&db, OWNER.id, &RecoveryPhrase::generate().unwrap()).unwrap();
    engine.introduce(name, name).unwrap();
    Device { db, engine }
}

fn link(host: &Device, name: &str) -> Device {
    host.engine.add_peer(name, name).unwrap();
    let (db, user) = empty_db();
    assert!(Engine::can_join(&db, user, &[]).unwrap());
    let welcome = host.engine.welcome().unwrap();
    let engine = Engine::join_peer(&db, user, &welcome, &[]).unwrap();
    engine.introduce(name, name).unwrap();
    Device { db, engine }
}

fn call(from: (&str, &Device), to: (&str, &Device)) -> SyncResult<Report> {
    let wire = Wire::new(from.0, &to.1.engine, 0, 0);
    from.1.engine.sync_peer(to.0, &wire)
}

fn names(device: &Device) -> Vec<String> {
    let peers = device.engine.peers().unwrap();
    peers.into_iter().map(|p| p.name).collect()
}

#[test]
fn linking_with_one_device_links_with_all() {
    let a = first("a");
    let card = a.create("hello");
    a.edit(card, "hello", Some(b"image"));
    let b = link(&a, "b");
    let report = call(("b", &b), ("a", &a)).unwrap();
    assert_eq!((report.received, report.missing_attachments), (1, 0));
    assert_eq!(b.titles(), ["hello"]);
    b.check_content();

    // The third one is linked by the second, and the first hears of it.
    let c = link(&b, "c");
    assert_eq!(names(&c), ["a", "b"]);
    assert!(matches!(call(("c", &c), ("a", &a)), Err(SyncError::Io(_))));
    call(("a", &a), ("b", &b)).unwrap();
    call(("c", &c), ("a", &a)).unwrap();
    assert_eq!(c.titles(), ["hello"]);
    c.check_content();
    assert!(!a.engine.has_news_for("c").unwrap());
    a.create("more");
    assert!(a.engine.has_news_for("c").unwrap());
}

#[test]
fn a_removed_device_is_not_served_by_any() {
    let a = first("a");
    let b = link(&a, "b");
    let c = link(&a, "c");
    call(("a", &a), ("b", &b)).unwrap();
    a.engine.remove_peer("c").unwrap();
    call(("a", &a), ("b", &b)).unwrap();
    assert_eq!(names(&b), ["a"]);
    for (name, device) in [("a", &a), ("b", &b)] {
        assert!(call(("c", &c), (name, device)).is_err());
        let refused = device.engine.answer("c", b"\0anything");
        assert!(matches!(refused, Err(SyncError::NotLinked)));
    }
    // Saying its name again does not bring it back; linking does.
    c.engine.introduce("c", "other name").unwrap();
    assert!(call(("c", &c), ("a", &a)).is_err());
    a.engine.add_peer("c", "c").unwrap();
    call(("c", &c), ("a", &a)).unwrap();
}

#[test]
fn devices_learn_where_the_others_are() {
    let a = first("a");
    let at = |port: u16| vec![std::net::SocketAddr::from(([1, 2, 3, 4], port))];
    let relay = || Some("https://relay.example/".to_owned());
    a.engine.set_reach(relay(), at(1)).unwrap();
    // The one that links knows it from the start.
    let b = link(&a, "b");
    let known = |device: &Device, id: &str| device.engine.reach_of(id).unwrap();
    assert_eq!(known(&b, "a").unwrap().addresses, at(1));
    assert_eq!(known(&b, "a").unwrap().relay, relay());
    b.engine.set_reach(None, at(2)).unwrap();
    call(("b", &b), ("a", &a)).unwrap();
    assert_eq!(known(&a, "b").unwrap().addresses, at(2));

    // Changes also travel through a store, both ways, and old files go away.
    let folder = tempfile::tempdir().unwrap();
    let store = FolderStore::new(folder.path());
    for device in [&a, &b] {
        device.engine.add_store("f", &store).unwrap();
    }
    for port in [3, 4] {
        a.engine.set_reach(relay(), at(port)).unwrap();
        b.engine.set_reach(None, at(port)).unwrap();
        for device in [&a, &b, &a] {
            device.engine.sync("f", &store).unwrap();
        }
        assert_eq!(known(&b, "a").unwrap().addresses, at(port));
        assert_eq!(known(&a, "b").unwrap().addresses, at(port));
        let files = store.list("devices").unwrap();
        assert_eq!(files.len(), 2, "{files:?}");
        for file in files {
            let content = store.get(&format!("devices/{file}")).unwrap().unwrap();
            assert!(!content.windows(5).any(|w| w == b"relay"));
        }
    }

    // A removed one is forgotten, and what it says later does not bring it back.
    a.engine.remove_peer("b").unwrap();
    b.engine.set_reach(None, at(9)).unwrap();
    b.engine.sync("f", &store).unwrap();
    a.engine.sync("f", &store).unwrap();
    assert!(known(&a, "b").is_none());
    assert!(a.engine.peers().unwrap().is_empty());
}

#[test]
fn another_vault_understands_nothing() {
    let (a, b) = (first("a"), first("b"));
    a.create("secret");
    a.engine.add_peer("b", "b").unwrap();
    b.engine.add_peer("a", "a").unwrap();
    assert!(call(("b", &b), ("a", &a)).is_err());
    assert!(b.titles().is_empty());
    let welcome = a.engine.welcome().unwrap();
    assert!(matches!(
        b.engine.meet(&welcome),
        Err(SyncError::OtherVault)
    ));
}

/// Nobody tells the engine that the database went back (a disk image, a snapshot). Changes
/// lost here come back from the other device, and new ones are not taken for them.
#[test]
fn a_database_that_went_back_gets_everything_again() {
    let folder = tempfile::tempdir().unwrap();
    let a = first("a");
    let kept = a.create("kept");
    let edited = a.create("edited");
    let b = link(&a, "b");
    call(("a", &a), ("b", &b)).unwrap();
    let copy = a.db.backup(folder.path()).unwrap();

    a.edit(edited, "edited after the copy", None);
    a.create("created after the copy");
    call(("a", &a), ("b", &b)).unwrap();

    let db = Database::open(&copy, None).unwrap();
    let engine = Engine::open(&db, a.engine.key().clone()).unwrap();
    engine.introduce("a", "a").unwrap();
    let back = Device { db, engine };
    back.edit(edited, "edited after going back", None);
    back.edit(kept, "kept, edited", None);
    let report = call(("b", &b), ("a", &back)).unwrap();
    assert_eq!(report.conflicts, 1);
    call(("a", &back), ("b", &b)).unwrap();
    assert_eq!(back.view(), b.view());
    let all = back.reachable();
    for title in [
        "edited after the copy",
        "edited after going back",
        "created after the copy",
        "kept, edited",
    ] {
        assert!(all.contains(title), "{title}");
    }
}

/// The disk of a device is copied, and both go on with the same network identity.
#[test]
fn two_copies_of_a_device_do_not_lose_changes() {
    let folder = tempfile::tempdir().unwrap();
    let a = first("a");
    let card = a.create("card");
    let b = link(&a, "b");
    call(("a", &a), ("b", &b)).unwrap();
    let copy = a.db.backup(folder.path()).unwrap();
    let db = Database::open(&copy, None).unwrap();
    let engine = Engine::open(&db, a.engine.key().clone()).unwrap();
    let twin = Device { db, engine };
    a.edit(card, "one", None);
    twin.edit(card, "two", None);
    for _ in 0..3 {
        call(("a", &a), ("b", &b)).unwrap();
        call(("a", &twin), ("b", &b)).unwrap();
    }
    call(("a", &a), ("b", &b)).unwrap();
    assert_eq!(a.view(), b.view());
    assert_eq!(twin.view(), b.view());
    let all = b.reachable();
    assert!(all.contains("one") && all.contains("two"));
    // They stop disturbing each other.
    let report = call(("a", &twin), ("b", &b)).unwrap();
    assert!(!report.was_cloned);
}

/// Waits with the first request until the other device has one to send too.
struct AtOnce<'a>(Wire, &'a Barrier, std::sync::atomic::AtomicBool);

impl Link for AtOnce<'_> {
    fn ask(&self, request: &[u8]) -> io::Result<Vec<u8>> {
        if !self.2.swap(true, std::sync::atomic::Ordering::SeqCst) {
            self.1.wait();
        }
        self.0.ask(request)
    }
}

#[test]
fn if_both_call_at_once_one_gives_way() {
    let a = first("a");
    let b = link(&a, "b");
    let barrier = Barrier::new(2);
    for n in 0..20 {
        a.create(&format!("a{n}"));
        b.create(&format!("b{n}"));
        let wire = |from: &str, to: &Device| {
            AtOnce(Wire::new(from, &to.engine, 0, 0), &barrier, false.into())
        };
        let (ab, ba) = (wire("a", &b), wire("b", &a));
        let (x, y) = std::thread::scope(|s| {
            let x = s.spawn(|| a.engine.sync_peer("b", &ab));
            let y = s.spawn(|| b.engine.sync_peer("a", &ba));
            (x.join().unwrap(), y.join().unwrap())
        });
        assert!(x.is_ok_and(|r| !r.was_cloned));
        assert!(matches!(y, Err(SyncError::Busy)));
        assert_eq!(a.view(), b.view());
    }
}

/// While a device is being served it does not call back, unless the other one went away.
#[test]
fn a_call_cut_short_does_not_block_for_long() {
    let a = first("a");
    let b = link(&a, "b");
    for seed in 0..50 {
        let _ = a
            .engine
            .sync_peer("b", &Wire::new("a", &b.engine, seed, 40));
    }
    let _ = a.engine.sync_peer("b", &Wire::new("a", &b.engine, 1, 100));
    b.engine
        .answer("a", b"\0not a message")
        .expect_err("it cannot be read");
    let patient = Device {
        engine: b.engine.clone().wait_for_peers(Duration::ZERO),
        db: b.db.clone(),
    };
    call(("b", &patient), ("a", &a)).unwrap();
}
