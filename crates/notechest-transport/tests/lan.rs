//! Two devices on this computer, connected for real.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use notechest_core::{Actor, LockMode, NewCard, UserId};
use notechest_db::Database;
use notechest_sync::{
    Engine, Link as _, LinkAnswer, LinkCode, LinkKey, LinkRequest, RecoveryPhrase, SyncError,
};
use notechest_transport::{Config, Lan, Service, Target, TransportError};

struct Device {
    engine: Engine,
    id: String,
    code: Option<LinkKey>,
    asked: AtomicUsize,
}

impl Service for Device {
    fn is_linked(&self, id: &str) -> bool {
        self.engine.peers().unwrap().iter().any(|p| p.id == id)
    }
    fn answer(&self, id: &str, request: &[u8]) -> Option<Vec<u8>> {
        self.engine.answer(id, request).ok().map(|a| a.reply)
    }
    fn link(&self, id: &str, request: &[u8]) -> Option<Vec<u8>> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let key = self.code.as_ref()?;
        let request = LinkRequest::open(key, id, &self.id, request).ok()?;
        self.engine.add_peer(id, &request.name).unwrap();
        let answer = LinkAnswer::Welcome(self.engine.welcome().unwrap());
        answer.seal(key, &self.id, id).ok()
    }
}

/// A device that only wants to link.
struct Nobody;
impl Service for Nobody {
    fn is_linked(&self, _: &str) -> bool {
        false
    }
    fn answer(&self, _: &str, _: &[u8]) -> Option<Vec<u8>> {
        None
    }
    fn link(&self, _: &str, _: &[u8]) -> Option<Vec<u8>> {
        None
    }
}

fn config(known: BTreeMap<String, SocketAddr>) -> Config {
    Config {
        secret: Lan::new_secret(),
        port: 0,
        known,
        vpn: BTreeMap::new(),
        discovery: false,
        internet: None,
    }
}

fn collection() -> (Database, UserId) {
    let db = Database::open_in_memory().unwrap();
    let user = db.create_user("me", "Me", None, true).unwrap().id;
    (db, user)
}

fn titles(db: &Database) -> Vec<String> {
    let user = db.list_users().unwrap()[0].id;
    let cards = db.list_cards(user, &Default::default()).unwrap();
    let mut titles: Vec<_> = cards.into_iter().map(|c| c.title).collect();
    titles.sort();
    titles
}

fn write(db: &Database, title: &str, size: usize) {
    let user = db.list_users().unwrap()[0].id;
    let card = NewCard {
        title: title.into(),
        content: "x".repeat(size),
        plain_text: String::new(),
        lock_mode: LockMode::None,
    };
    db.create_card(&Actor::user(user), card).unwrap();
}

fn host(code: &LinkCode) -> (Database, Arc<Device>, Lan) {
    let (db, user) = collection();
    let phrase = RecoveryPhrase::generate().unwrap();
    let engine = Engine::start(&db, user, &phrase).unwrap();
    let config = config(BTreeMap::new());
    let device = Arc::new(Device {
        id: Lan::id_of(&config.secret),
        engine,
        code: Some(code.key().unwrap()),
        asked: AtomicUsize::new(0),
    });
    device.engine.introduce(&device.id, "host").unwrap();
    let lan = Lan::start(config, device.clone()).unwrap();
    assert_eq!(lan.id(), device.id);
    (db, device, lan)
}

#[test]
fn a_device_links_by_address_and_syncs() {
    let code = LinkCode::generate().unwrap();
    let (host_db, host, host_lan) = host(&code);
    write(&host_db, "from the host", 10);
    write(&host_db, "a long one", 5_000_000);
    let at = SocketAddr::from(([127, 0, 0, 1], host_lan.port()));

    let mine = config(BTreeMap::new());
    let secret = mine.secret.clone();
    let id = Lan::id_of(&secret);
    let lan = Lan::start(mine, Arc::new(Nobody)).unwrap();
    let ask = |code: &LinkCode| {
        let key = code.key().unwrap();
        let answer = lan.ask_to_link(&Target::Address(at), Duration::from_secs(1), |to| {
            let request = LinkRequest {
                name: "new".into(),
                vault: None,
            };
            request.seal(&key, &id, to).ok()
        });
        answer.map(|(from, a)| LinkAnswer::open(&key, &from, &id, &a).unwrap())
    };
    // Only while a code is shown can it be found by address.
    assert!(matches!(ask(&code), Err(TransportError::NotFound)));
    let door = host_lan.open_door().unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let wrong = LinkCode::generate().unwrap();
    assert!(matches!(ask(&wrong), Err(TransportError::NotAccepted)));
    assert!(host.engine.peers().unwrap().is_empty());
    let welcome = ask(&code).unwrap().accepted().unwrap();
    assert_eq!(host.asked.load(Ordering::SeqCst), 2);
    drop(door);

    let (db, user) = collection();
    let engine = Engine::join_peer(&db, user, &welcome, &[]).unwrap();
    engine.introduce(&id, "new").unwrap();
    let report = engine
        .sync_peer(&host.id, &lan.connect(&host.id, None).unwrap())
        .unwrap();
    assert!(report.received > 0);
    assert_eq!(titles(&db), ["a long one", "from the host"]);

    // The host calls back where it saw the new one, which now answers.
    drop(lan);
    let device = Arc::new(Device {
        engine,
        id: id.clone(),
        code: None,
        asked: AtomicUsize::new(0),
    });
    let port = host_lan.known()[&id].port();
    let again = Config {
        secret,
        port,
        ..config(BTreeMap::new())
    };
    let _lan = Lan::start(again, device).unwrap();
    write(&host_db, "later", 10);
    host.engine
        .sync_peer(&id, &host_lan.connect(&id, None).unwrap())
        .unwrap();
    assert_eq!(titles(&db), ["a long one", "from the host", "later"]);
}

#[test]
fn starting_again_keeps_the_port() {
    let lan = Lan::start(config(BTreeMap::new()), Arc::new(Nobody)).unwrap();
    let port = lan.port();
    let mut lan = Some(lan);
    for _ in 0..5 {
        drop(lan.take());
        let again = Config {
            port,
            ..config(BTreeMap::new())
        };
        let again = Lan::start(again, Arc::new(Nobody)).unwrap();
        assert_eq!(again.port(), port);
        lan = Some(again);
    }
    // Somebody else has it: another one does.
    let other = Config {
        port,
        ..config(BTreeMap::new())
    };
    let other = Lan::start(other, Arc::new(Nobody)).unwrap();
    assert_ne!(other.port(), port);
}

#[test]
fn a_stranger_is_told_it_is_not_linked() {
    let (_db, host, host_lan) = host(&LinkCode::generate().unwrap());
    let at = SocketAddr::from(([127, 0, 0, 1], host_lan.port()));
    let known = BTreeMap::from([(host.id.clone(), at)]);
    let lan = Lan::start(config(known), Arc::new(Nobody)).unwrap();
    let refused = lan
        .connect(&host.id, None)
        .and_then(|c| c.ask(b"hello").map_err(Into::into));
    let kind = match refused {
        Err(TransportError::Io(e)) => Some(e.kind()),
        _ => None,
    };
    assert_eq!(kind, Some(io::ErrorKind::PermissionDenied));
    // Somebody else at that address is not taken for the device.
    let other = Lan::id_of(&Lan::new_secret());
    let known = BTreeMap::from([(other.clone(), at)]);
    let lan = Lan::start(config(known), Arc::new(Nobody)).unwrap();
    assert!(matches!(
        lan.connect(&other, None),
        Err(TransportError::NotFound)
    ));
    assert!(matches!(
        lan.ask_to_link(
            &Target::Address(([8, 8, 8, 8], 1).into()),
            Duration::ZERO,
            |_| None
        ),
        Err(TransportError::NotLocal)
    ));
}

#[test]
fn an_error_of_the_engine_hangs_up() {
    let (_db, host, host_lan) = host(&LinkCode::generate().unwrap());
    let mine = config(BTreeMap::from([(
        host.id.clone(),
        SocketAddr::from(([127, 0, 0, 1], host_lan.port())),
    )]));
    host.engine
        .add_peer(&Lan::id_of(&mine.secret), "linked, without the key")
        .unwrap();
    let lan = Lan::start(mine, Arc::new(Nobody)).unwrap();
    let connection = lan.connect(&host.id, None).unwrap();
    assert!(connection.ask(b"\0junk").is_err());
    assert!(matches!(
        host.engine.sync_peer("nobody", &connection),
        Err(SyncError::NotLinked)
    ));
}
