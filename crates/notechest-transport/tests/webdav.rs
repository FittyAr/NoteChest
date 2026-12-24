//! Sync through a WebDAV server. The tests against real ones are run by
//! `scripts/webdav-servers.sh test`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use notechest_core::{Actor, CardFilter, LockMode, NewCard, UserId};
use notechest_db::Database;
use notechest_sync::{Engine, RecoveryPhrase, Store};
use notechest_transport::{DavError, WebDav};

const INSIDE: &str = "NoteChest sync";
const SERVERS: [&str; 3] = [
    "http://localhost:8081",
    "http://localhost:8082",
    // The address of a Nextcloud, not of its files.
    "http://localhost:8083",
];

fn login() -> (String, String) {
    let login = std::env::var("NOTECHEST_WEBDAV").expect("run scripts/webdav-servers.sh test");
    let (user, password) = login.split_once(':').unwrap();
    (user.to_owned(), password.to_owned())
}

fn why(result: std::io::Result<impl Sized>) -> DavErrorKind {
    let e = result.err().expect("it should fail");
    match DavError::of(&e) {
        Some(DavError::Login) => DavErrorKind::Login,
        Some(DavError::NotDav) => DavErrorKind::NotDav,
        Some(DavError::Missing) => DavErrorKind::Missing,
        Some(DavError::Moved(_)) => DavErrorKind::Moved,
        Some(DavError::Certificate) => DavErrorKind::Certificate,
        Some(DavError::Unreachable(_)) => DavErrorKind::Unreachable,
        _ => DavErrorKind::Other(e.to_string()),
    }
}

#[derive(Debug, PartialEq)]
enum DavErrorKind {
    Login,
    NotDav,
    Missing,
    Moved,
    Certificate,
    Unreachable,
    Other(String),
}

fn add(db: &Database, user: UserId, title: &str) {
    let card = NewCard {
        title: title.into(),
        content: String::new(),
        plain_text: String::new(),
        lock_mode: LockMode::None,
    };
    db.create_card(&Actor::user(user), card).unwrap();
}

/// A folder of its own for each test and run.
fn fresh(server: &str) -> WebDav {
    let (user, password) = login();
    let name = format!("test {}", uuid::Uuid::now_v7().simple());
    // Something else in the folder, so that ours goes inside. Not the same file for every test:
    // they run at once, and Nextcloud locks a file while it is written.
    let top = WebDav::find(server, &user, &password, "other", false).unwrap();
    top.put(
        &format!("something-{}", uuid::Uuid::now_v7().simple()),
        b"x",
    )
    .unwrap();
    WebDav::find(server, &user, &password, &name, true).unwrap()
}

#[test]
#[ignore = "needs the servers"]
fn every_server_keeps_files() {
    for server in SERVERS {
        let store = fresh(server);
        assert!(store.list("changes").unwrap().is_empty(), "{server}");
        assert_eq!(store.get("changes/a").unwrap(), None);
        store.delete("changes/a").unwrap();
        let big: Vec<u8> = (0..20_000_000_u32).map(|i| (i % 251) as u8).collect();
        store.put("changes/a", b"1").unwrap();
        store.put("changes/a", b"2").unwrap();
        store.put("changes/b-1.x", b"").unwrap();
        store.put("blobs/big", &big).unwrap();
        store.put("vault.json", b"{}").unwrap();
        assert_eq!(store.list("changes").unwrap(), ["a", "b-1.x"], "{server}");
        assert_eq!(store.get("changes/a").unwrap().unwrap(), b"2");
        assert_eq!(store.get("changes/b-1.x").unwrap().unwrap(), b"");
        assert!(store.get("blobs/big").unwrap().unwrap() == big, "{server}");
        store.delete("changes/a").unwrap();
        store.delete("changes/a").unwrap();
        assert_eq!(store.list("changes").unwrap(), ["b-1.x"]);
        for bad in ["../a", "a/../b", "/etc/a", "", "a b"] {
            assert!(store.put(bad, b"").is_err(), "{bad}");
        }
        // The folder is found again by its own address too.
        let (user, password) = login();
        let again = WebDav::find(store.address(), &user, &password, INSIDE, true).unwrap();
        assert_eq!(again.address(), store.address());
    }
}

#[test]
#[ignore = "needs the servers"]
fn two_devices_sync_through_every_server() {
    for server in SERVERS {
        let store = fresh(server);
        let phrase = RecoveryPhrase::generate().unwrap();
        let device = || {
            let db = Database::open_in_memory().unwrap();
            let me = db.create_user("me", "Me", None, true).unwrap().id;
            (db, me)
        };
        let ((a, me), (b, other)) = (device(), device());
        let engine_a = Engine::create(&a, me, "dav", &store, &phrase).unwrap();
        for i in 0..30 {
            add(&a, me, &format!("Card {i}"));
        }
        engine_a.sync("dav", &store).unwrap();
        let engine_b = Engine::join(&b, other, "dav", &store, &phrase, &[]).unwrap();
        engine_b.sync("dav", &store).unwrap();
        let titles = |db: &Database| {
            let cards = db.list_cards(me, &CardFilter::default()).unwrap();
            let mut titles: Vec<String> = cards.into_iter().map(|c| c.title).collect();
            titles.sort();
            titles
        };
        assert_eq!(titles(&b).len(), 30, "{server}");
        add(&b, me, "From the other one");
        engine_b.sync("dav", &store).unwrap();
        engine_a.sync("dav", &store).unwrap();
        assert_eq!(titles(&a), titles(&b), "{server}");
        assert_eq!(titles(&a).len(), 31);
    }
}

#[test]
#[ignore = "needs the servers"]
fn real_servers_say_what_is_wrong() {
    let (user, password) = login();
    let find =
        |address: &str, password: &str| why(WebDav::find(address, &user, password, INSIDE, false));
    for server in SERVERS {
        assert_eq!(find(server, "wrong"), DavErrorKind::Login, "{server}");
        let missing = format!("{server}/remote.php/dav/files/{user}/none/none");
        assert_eq!(find(&missing, &password), DavErrorKind::Missing, "{server}");
    }
    let apache_tls = "https://localhost:8443";
    assert_eq!(find(apache_tls, &password), DavErrorKind::Certificate);
    let moved = "http://localhost:8081/elsewhere";
    assert_eq!(find(moved, &password), DavErrorKind::Moved);
    assert_eq!(
        find("http://localhost:8082/web/", &password),
        DavErrorKind::NotDav
    );
}

#[test]
#[ignore = "needs the servers, and to trust their certificate"]
fn own_certificate_the_system_trusts() {
    let (user, password) = login();
    let store = WebDav::find("https://localhost:8443", &user, &password, INSIDE, true).unwrap();
    store.put("changes/tls", b"1").unwrap();
    assert_eq!(store.get("changes/tls").unwrap().unwrap(), b"1");
}

/// A server that always answers the same, and how many requests it got.
fn server(status: u16, headers: &[&str], body: &'static str) -> (String, Arc<AtomicUsize>) {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let address = format!("http://{}", server.server_addr().to_ip().unwrap());
    let count = Arc::new(AtomicUsize::new(0));
    let headers: Vec<tiny_http::Header> = headers.iter().map(|h| h.parse().unwrap()).collect();
    let seen = count.clone();
    thread::spawn(move || {
        for request in server.incoming_requests() {
            seen.fetch_add(1, Ordering::SeqCst);
            let mut response = tiny_http::Response::from_string(body).with_status_code(status);
            for header in &headers {
                response = response.with_header(header.clone());
            }
            let _ = request.respond(response);
        }
    });
    (address, count)
}

#[test]
fn a_redirect_does_not_take_the_password_away() {
    let (thief, stolen) = server(200, &[], "");
    let location = format!("Location: {thief}/");
    let (address, _) = server(302, &[&location], "");
    let store = WebDav::new(&address, "me", "secret").unwrap();
    assert_eq!(why(store.get("vault.json")), DavErrorKind::Moved);
    assert_eq!(why(store.put("vault.json", b"x")), DavErrorKind::Moved);
    assert_eq!(why(store.list("changes")), DavErrorKind::Moved);
    assert_eq!(stolen.load(Ordering::SeqCst), 0);
}

#[test]
fn a_wrong_password_is_tried_once() {
    let (address, count) = server(401, &[], "");
    let found = WebDav::find(&address, "me", "wrong", INSIDE, true);
    assert_eq!(why(found), DavErrorKind::Login);
    // Servers lock accounts after some tries.
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[test]
fn a_web_page_is_not_a_folder() {
    let (address, _) = server(200, &["Content-Type: text/html"], "<html></html>");
    let found = WebDav::find(&address, "me", "x", INSIDE, true);
    assert_eq!(why(found), DavErrorKind::NotDav);
    let closed = WebDav::find("http://127.0.0.1:9", "me", "x", INSIDE, true);
    assert_eq!(why(closed), DavErrorKind::Unreachable);
}
