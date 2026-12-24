//! Two devices in separate networks. `scripts/relay-networks.sh test` runs both halves, each
//! behind its own router; without it they do nothing.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use notechest_core::{Actor, LockMode, NewCard, UserId};
use notechest_db::Database;
use notechest_sync::{Engine, LinkAnswer, LinkCode, LinkKey, LinkRequest, RecoveryPhrase};
use notechest_transport::{
    Config, Internet, Lan, RelayState, Service, Target, TransportError, is_local,
};
use zeroize::Zeroizing;

const TOKEN: &str = "tester-token";

struct Host {
    engine: Engine,
    id: String,
    key: LinkKey,
}

impl Service for Host {
    fn is_linked(&self, id: &str) -> bool {
        self.engine.peers().unwrap().iter().any(|p| p.id == id)
    }
    fn answer(&self, id: &str, request: &[u8]) -> Option<Vec<u8>> {
        self.engine.answer(id, request).ok().map(|a| a.reply)
    }
    fn link(&self, id: &str, request: &[u8]) -> Option<Vec<u8>> {
        let request = LinkRequest::open(&self.key, id, &self.id, request).ok()?;
        self.engine.add_peer(id, &request.name).unwrap();
        let answer = LinkAnswer::Welcome(self.engine.welcome().unwrap());
        answer.seal(&self.key, &self.id, id).ok()
    }
}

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

fn config(internet: Option<Internet>) -> Config {
    Config {
        secret: Lan::new_secret(),
        port: 0,
        known: BTreeMap::new(),
        vpn: BTreeMap::new(),
        discovery: false,
        internet,
    }
}

fn with_relay(relay: &str, token: &str) -> Option<Internet> {
    Some(Internet {
        relay: Some(relay.to_owned()),
        token: Some(Zeroizing::new(token.to_owned())),
    })
}

fn collection() -> (Database, UserId) {
    let db = Database::open_in_memory().unwrap();
    let user = db.create_user("me", "Me", None, true).unwrap().id;
    (db, user)
}

fn write(db: &Database, title: &str) {
    // Joining changes the identity of the user.
    let user = db.list_users().unwrap()[0].id;
    let card = NewCard {
        title: title.into(),
        content: "x".repeat(500_000),
        plain_text: String::new(),
        lock_mode: LockMode::None,
    };
    db.create_card(&Actor::user(user), card).unwrap();
}

fn wait<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = f() {
            return value;
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "waited for {what}"
        );
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[test]
fn the_address_of_a_relay_is_checked() {
    let url = |relay: &str| with_relay(relay, "").unwrap().relay_url();
    assert_eq!(
        url(" relay.example ").unwrap().unwrap(),
        "https://relay.example/"
    );
    assert!(url("http://192.168.1.5:3340").is_ok());
    assert!(matches!(
        url("http://relay.example"),
        Err(TransportError::BadRelay)
    ));
    assert_eq!(url("  ").unwrap(), None);
    // Without a relay there is nothing public to tell in most networks; never private ones.
    let lan = Lan::start(config(Some(Internet::default())), Arc::new(Nobody)).unwrap();
    let (relay, addresses) = lan.reach();
    assert!(relay.is_none() && addresses.iter().all(|a| !is_local(*a)));
    assert_eq!(lan.relay_state(), None);
    let lan = Lan::start(config(None), Arc::new(Nobody)).unwrap();
    assert_eq!(lan.reach(), (None, Vec::new()));
}

/// The one that shows the code, in one network.
#[test]
#[ignore = "needs scripts/relay-networks.sh"]
fn host() {
    let folder = std::env::var("NOTECHEST_SHARED").unwrap();
    let folder = Path::new(&folder);
    let relay = std::env::var("NOTECHEST_RELAY").unwrap();
    if !relay.is_empty() {
        let wrong = config(with_relay(&relay, "wrong"));
        let refused = Lan::start(wrong, Arc::new(Nobody)).unwrap();
        wait("a refusal", || {
            (refused.relay_state() == Some(RelayState::Refused)).then_some(())
        });
    }

    let (db, user) = collection();
    let engine = Engine::start(&db, user, &RecoveryPhrase::generate().unwrap()).unwrap();
    write(&db, "from the host");
    let config = config(with_relay(&relay, TOKEN));
    let id = Lan::id_of(&config.secret);
    let code = LinkCode::generate().unwrap();
    engine.introduce(&id, "host").unwrap();
    let service = Arc::new(Host {
        engine: engine.clone(),
        id: id.clone(),
        key: code.key().unwrap(),
    });
    let lan = Lan::start(config, service).unwrap();
    wait("the relay", || {
        (relay.is_empty() || lan.relay_state() == Some(RelayState::Connected)).then_some(())
    });
    let public = wait("a public address", || {
        let (_, addresses) = lan.reach();
        (!addresses.is_empty()).then_some(addresses)
    });
    println!("public: {public:?}");
    let invitation = format!("{id} {} {}", *code.text(), public[0]);
    engine.set_reach(lan.reach().0, public).unwrap();
    std::fs::write(folder.join("new"), invitation).unwrap();
    std::fs::rename(folder.join("new"), folder.join("invitation")).unwrap();
    wait("the cards", || {
        let cards = db.list_cards(user, &Default::default()).unwrap();
        (cards.len() == 2).then_some(())
    });
    wait("the other side", || {
        folder.join("done").exists().then_some(())
    });
}

/// The one that joins, in the other network.
#[test]
#[ignore = "needs scripts/relay-networks.sh"]
fn guest() {
    let folder = std::env::var("NOTECHEST_SHARED").unwrap();
    let folder = Path::new(&folder);
    let relay = std::env::var("NOTECHEST_RELAY").unwrap();
    let direct = std::env::var("NOTECHEST_DIRECT").unwrap() == "yes";
    let invitation = wait("the invitation", || {
        std::fs::read_to_string(folder.join("invitation")).ok()
    });
    let mut parts = invitation.split(' ');
    let mut part = || parts.next().unwrap();
    let (host, code, address) = (part(), part(), part());
    let key = LinkCode::parse(code).unwrap().key().unwrap();
    let config = config(with_relay(&relay, TOKEN));
    let id = Lan::id_of(&config.secret);
    let lan = Lan::start(config, Arc::new(Nobody)).unwrap();
    let at = Target::Far {
        id: host.to_owned(),
        // One of the two is enough.
        addresses: if relay.is_empty() {
            vec![address.parse().unwrap()]
        } else {
            Vec::new()
        },
        relay: Some(relay.clone()).filter(|r| !r.is_empty()),
    };
    let request = LinkRequest {
        name: "guest".into(),
        vault: None,
    };
    let (from, answer) = lan
        .ask_to_link(&at, Duration::from_secs(20), |to| {
            request.seal(&key, &id, to).ok()
        })
        .unwrap();
    assert_eq!(from, host);
    let answer = LinkAnswer::open(&key, &from, &id, &answer).unwrap();
    let (db, user) = collection();
    let engine = Engine::join_peer(&db, user, &answer.accepted().unwrap(), &[]).unwrap();
    engine.introduce(&id, "guest").unwrap();
    write(&db, "from the guest");
    let reach = engine.reach_of(host).unwrap().unwrap();
    assert!(reach.relay.is_some() != relay.is_empty() && !reach.addresses.is_empty());
    let connection = lan.connect(host, Some(&reach)).unwrap();
    let report = engine.sync_peer(host, &connection).unwrap();
    assert_eq!((report.sent, report.received), (1, 1));
    let start = Instant::now();
    while connection.is_relayed() && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(100));
    }
    println!(
        "relayed: {} after {:?}",
        connection.is_relayed(),
        start.elapsed()
    );
    std::fs::write(folder.join("done"), "").unwrap();
    assert_eq!(!connection.is_relayed(), direct);
}
