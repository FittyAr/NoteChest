//! Syncing with the user's other devices, in the local network or through the internet, and
//! linking one more.
//!
//! `notechest-transport` connects and `notechest-sync` talks; here is what decides: who is
//! answered, what the user is asked, and when to call each device.

use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD as B64, URL_SAFE_NO_PAD};
use notechest_i18n::t;
use notechest_sync::{
    Engine, LinkAnswer, LinkCode, LinkKey, LinkRequest, Peer, Report, SyncError, SyncResult,
};
use notechest_transport::{
    Config, DEFAULT_PORT, Door, Internet, Lan, RelayState, Service, Target, TransportError,
    VpnPlace, is_vpn,
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::places::{SyncInternet, SyncLan};
use crate::text::{describe, describe_network, say, told};

/// How long a code is good for.
pub const CODE_LASTS: Duration = Duration::from_secs(10 * 60);
/// How long the user has to answer another device. It waits a bit longer.
const DECISION: Duration = Duration::from_secs(150);
/// How long to look for the device that shows a code. Devices announce themselves every few
/// seconds.
const SEARCH: Duration = Duration::from_secs(20);
/// How often to call a device that is not there, through the internet: looking for it takes
/// several seconds, and it calls by itself when it is back.
const CALL_AGAIN: Duration = Duration::from_secs(5 * 60);
/// How an invitation starts. The rest is JSON in base64.
const INVITATION: &str = "notechest-link:";

/// What was heard of a device since the start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Contact {
    /// The last round that finished well (ms).
    pub synced: Option<i64>,
    /// The last attempt did not find it.
    pub away: bool,
    /// It does not count this device as linked.
    pub refused: bool,
    /// The last call that did not find it.
    called: Option<Instant>,
}

/// A code being shown.
struct Code {
    code: LinkCode,
    key: LinkKey,
    until: Instant,
    _door: Option<Door>,
}

/// A device that knows the code and waits for the user.
struct Asking {
    name: String,
    answer: mpsc::Sender<bool>,
    /// The user was told.
    told: bool,
}

/// What the app says about itself.
#[derive(Clone, Debug)]
pub struct Hooks {
    /// The name other devices of the user see.
    pub name: String,
    /// Whether the collection cannot be touched now.
    pub busy: fn() -> bool,
}

/// What happened since the last time the app looked.
#[derive(Debug, Default)]
pub struct News {
    /// Other devices left changes here.
    pub arrived: bool,
    /// A device began to wait for the user's answer.
    pub asks: bool,
    /// Something to draw changed.
    pub redraw: bool,
    /// Somebody who was away may be there: a round is worth it.
    pub call: bool,
    /// This device can be reached somewhere else; for [`Net::tell`].
    pub moved: Option<(Option<String>, Vec<SocketAddr>)>,
}

/// Answers other devices.
struct Host {
    hooks: Hooks,
    engine: Engine,
    id: String,
    /// The rounds of other devices changed something here.
    arrived: AtomicBool,
    /// Something to draw changed.
    changed: AtomicBool,
    contacts: Mutex<HashMap<String, Contact>>,
    code: Mutex<Option<Code>>,
    asking: Mutex<Option<Asking>>,
}

/// This device in the local network.
pub struct Net {
    host: Arc<Host>,
    lan: Lan,
    internet: Option<Internet>,
    /// Where the others were told that this device can be reached.
    told: Mutex<Option<(Option<String>, Vec<SocketAddr>)>>,
    /// How the relay was doing the last time it was drawn.
    relay_seen: Mutex<Option<RelayState>>,
}

/// All that a device in another network needs to ask to be let in: the code, and who shows
/// it and where. The user takes it there, in any way they trust.
#[derive(Serialize, Deserialize)]
pub struct Invitation {
    code: Zeroizing<String>,
    id: String,
    relay: Option<String>,
    token: Option<Zeroizing<String>>,
    addresses: Vec<SocketAddr>,
}

impl Invitation {
    fn text(&self) -> Option<Zeroizing<String>> {
        let json = Zeroizing::new(serde_json::to_vec(self).ok()?);
        let coded = Zeroizing::new(URL_SAFE_NO_PAD.encode(&*json));
        Some(Zeroizing::new(format!("{INVITATION}{}", *coded)))
    }

    fn parse(text: &str) -> Option<Self> {
        // Mail and chat programs may break a long line.
        let coded: Zeroizing<String> = Zeroizing::new(
            text.trim()
                .strip_prefix(INVITATION)?
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect(),
        );
        let json = Zeroizing::new(URL_SAFE_NO_PAD.decode(&*coded).ok()?);
        serde_json::from_slice(&json).ok()
    }

    fn internet(&self) -> Internet {
        Internet {
            relay: self.relay.clone(),
            token: self.token.clone(),
        }
    }
}

/// What the user entered to link this device.
pub enum Entered {
    /// The code, for a device in the same network, and its address if needed.
    Code(LinkCode, Option<SocketAddr>),
    /// What a device in another network needs.
    Invitation(LinkCode, Box<Invitation>),
}

impl Entered {
    /// How a link code is written, if `text` is one: capitals, and in groups.
    pub fn tidy_code(text: &str) -> Option<Zeroizing<String>> {
        LinkCode::parse(text).ok().map(|code| code.text())
    }

    /// The error is for the user.
    pub fn parse(code: &str, address: &str) -> Result<Self, String> {
        if let Some(invitation) = Invitation::parse(code) {
            let code = LinkCode::parse(&invitation.code).map_err(|_| t("sync.lan.bad_code"))?;
            return Ok(Self::Invitation(code, Box::new(invitation)));
        }
        let code = LinkCode::parse(code).map_err(|_| t("sync.lan.bad_code"))?;
        let at = parse_address(address);
        if at.is_none() && !address.trim().is_empty() {
            return Err(t("sync.lan.bad_address"));
        }
        Ok(Self::Code(code, at))
    }

    fn code(&self) -> &LinkCode {
        match self {
            Self::Code(code, _) | Self::Invitation(code, _) => code,
        }
    }

    /// The way to the other device, if it is not in this network.
    pub(crate) fn internet(&self) -> Option<Internet> {
        match self {
            Self::Code(..) => None,
            Self::Invitation(_, invitation) => Some(invitation.internet()),
        }
    }

    fn target(&self) -> Target {
        match self {
            Self::Code(_, None) => Target::Nearby,
            Self::Code(_, Some(at)) => Target::Address(*at),
            Self::Invitation(_, i) => Target::Far {
                id: i.id.clone(),
                relay: i.relay.clone(),
                addresses: i.addresses.clone(),
            },
        }
    }
}

/// Seal the setup of the internet, to keep it in the local preferences.
pub(crate) fn seal_internet(engine: &Engine, internet: &Internet) -> SyncResult<SyncInternet> {
    let relay = internet.relay_url().map_err(|e| told(&e))?;
    let token = internet.token.as_ref().filter(|t| !t.is_empty());
    Ok(SyncInternet {
        relay,
        token: token
            .map(|t| engine.seal_password(t).map(|t| B64.encode(t)))
            .transpose()?,
    })
}

fn open_internet(engine: &Engine, internet: &SyncInternet) -> SyncResult<Internet> {
    let open = |sealed: &String| {
        let sealed = B64.decode(sealed).map_err(std::io::Error::other)?;
        engine.open_password(&sealed)
    };
    Ok(Internet {
        relay: internet.relay.clone(),
        token: internet.token.as_ref().map(open).transpose()?,
    })
}

/// What a round with all the devices left.
#[derive(Default)]
pub struct PeerRound {
    /// What they brought.
    pub report: Report,
    /// Some device was there.
    pub reached: bool,
    /// A problem that does not go away by itself.
    pub problem: Option<SyncError>,
}

/// The name other devices of the user see.
pub fn device_name() -> String {
    let name = gethostname::gethostname().to_string_lossy().into_owned();
    let name: String = name.chars().filter(|c| !c.is_control()).take(60).collect();
    if name.trim().is_empty() {
        "NoteChest".into()
    } else {
        name
    }
}

pub(crate) fn sealed(engine: &Engine, secret: &[u8; 32]) -> SyncResult<String> {
    Ok(B64.encode(engine.seal_identity(secret)?))
}

/// An identity for this computer.
pub(crate) fn new_identity(engine: &Engine) -> SyncResult<SyncLan> {
    Ok(SyncLan {
        identity: sealed(engine, &Lan::new_secret())?,
        port: DEFAULT_PORT,
        known: BTreeMap::new(),
        vpn: BTreeMap::new(),
        internet: None,
    })
}

impl Service for Host {
    fn is_linked(&self, id: &str) -> bool {
        self.engine
            .peers()
            .is_ok_and(|peers| peers.iter().any(|p| p.id == id))
    }

    fn answer(&self, id: &str, request: &[u8]) -> Option<Vec<u8>> {
        if (self.hooks.busy)() {
            return None;
        }
        match self.engine.answer(id, request) {
            Ok(answer) => {
                if answer.changed {
                    self.arrived.store(true, Ordering::SeqCst);
                }
                let contact = Contact {
                    synced: Some(notechest_core::now_millis()),
                    ..Contact::default()
                };
                self.contacts.lock().insert(id.to_owned(), contact);
                Some(answer.reply)
            }
            Err(e) => {
                tracing::warn!("a device was not answered: {e}");
                None
            }
        }
    }

    fn link(&self, id: &str, request: &[u8]) -> Option<Vec<u8>> {
        let key = {
            let code = self.code.lock();
            let code = code.as_ref().filter(|c| c.until > Instant::now())?;
            code.key.clone()
        };
        let request = LinkRequest::open(&key, id, &self.id, request).ok()?;
        let answer = self.decide(id, request);
        // One use, whatever the answer.
        *self.code.lock() = None;
        self.changed.store(true, Ordering::SeqCst);
        match answer.and_then(|a| a.seal(&key, &self.id, id)) {
            Ok(answer) => Some(answer),
            Err(e) => {
                tracing::warn!("linking a device: {e}");
                None
            }
        }
    }
}

impl Host {
    fn decide(&self, id: &str, request: LinkRequest) -> SyncResult<LinkAnswer> {
        let vault = self.engine.welcome()?.vault();
        if request.vault.is_some_and(|v| v != vault) {
            return Ok(LinkAnswer::OtherVault);
        }
        let (answer, decision) = mpsc::channel();
        {
            let mut asking = self.asking.lock();
            if asking.is_some() {
                return Ok(LinkAnswer::Denied);
            }
            *asking = Some(Asking {
                name: request.name.clone(),
                answer,
                told: false,
            });
        }
        let yes = decision.recv_timeout(DECISION).unwrap_or(false);
        *self.asking.lock() = None;
        if !yes {
            return Ok(LinkAnswer::Denied);
        }
        self.engine.add_peer(id, &request.name)?;
        Ok(LinkAnswer::Welcome(self.engine.welcome()?))
    }
}

impl Net {
    /// Start answering. The error is for the user.
    pub fn start(engine: Engine, config: &SyncLan, hooks: Hooks) -> Result<Self, String> {
        let open = || -> SyncResult<_> {
            let sealed = B64
                .decode(&config.identity)
                .map_err(std::io::Error::other)?;
            let secret = engine.open_identity(&sealed)?;
            engine.introduce(&Lan::id_of(&secret), &hooks.name)?;
            let internet = config.internet.as_ref();
            let internet = internet.map(|i| open_internet(&engine, i)).transpose()?;
            Ok((secret, internet))
        };
        let (secret, internet) = open().map_err(|e| describe(&e))?;
        let host = Arc::new(Host {
            hooks,
            id: Lan::id_of(&secret),
            engine: engine.clone(),
            arrived: AtomicBool::new(false),
            changed: AtomicBool::new(false),
            contacts: Mutex::default(),
            code: Mutex::default(),
            asking: Mutex::default(),
        });
        let config = Config {
            secret,
            port: config.port,
            known: config.known.clone(),
            vpn: config.vpn.clone(),
            discovery: true,
            internet: internet.clone(),
        };
        let lan = Lan::start(config, host.clone()).map_err(|e| describe_network(&e))?;
        Ok(Self {
            host,
            lan,
            internet,
            told: Mutex::default(),
            relay_seen: Mutex::default(),
        })
    }

    /// Whether devices in other networks are looked for.
    pub fn is_far(&self) -> bool {
        self.internet.is_some()
    }

    /// The relay in use, and how it is doing.
    pub fn relay(&self) -> Option<(String, RelayState)> {
        let (relay, _) = self.lan.reach();
        let state = self.lan.relay_state().unwrap_or(RelayState::Away);
        Some((relay?, state))
    }

    /// Whether other networks can call this device without a relay.
    pub fn is_public(&self) -> bool {
        !self.lan.reach().1.is_empty()
    }

    /// Say in the next [`Net::news`] that changes arrived.
    pub(crate) fn show_now(&self) {
        self.host.arrived.store(true, Ordering::SeqCst);
    }

    /// Look at what happened. Call it every second or so; it does not block.
    pub fn news(&self) -> News {
        let mut news = News {
            arrived: self.host.arrived.swap(false, Ordering::SeqCst),
            redraw: self.host.changed.swap(false, Ordering::SeqCst),
            moved: self.moved(),
            ..News::default()
        };
        if let Some(asking) = self.host.asking.lock().as_mut() {
            news.asks = !std::mem::replace(&mut asking.told, true);
            news.redraw |= news.asks;
        }
        let relay = self.lan.relay_state();
        if std::mem::replace(&mut *self.relay_seen.lock(), relay) != relay {
            news.redraw = true;
            news.call = relay == Some(RelayState::Connected);
        }
        if news.call || news.moved.is_some() {
            // Whoever was not found may have been there all the time.
            self.insist();
        }
        news.call |= self.somebody_came();
        news
    }

    /// Keep where this device is, for the others to hear (blocking). Returns whether they
    /// did not know. With the internet off, it takes back what was said before.
    pub fn tell(&self, (relay, addresses): (Option<String>, Vec<SocketAddr>)) -> bool {
        let news = self.host.engine.set_reach(relay, addresses);
        news.inspect_err(|e| tracing::warn!("where this device is was not kept: {e}"))
            .unwrap_or(false)
    }

    /// Ask the device that shows a code to let this one in (blocking).
    pub(crate) fn ask(
        &self,
        entered: &Entered,
        name: &str,
        vault: Option<Uuid>,
    ) -> SyncResult<LinkAnswer> {
        ask(&self.lan, entered, name, vault)
    }

    /// Where this device can be reached, if the others do not know it yet.
    fn moved(&self) -> Option<(Option<String>, Vec<SocketAddr>)> {
        let now = self.lan.reach();
        let mut told = self.told.lock();
        if told.as_ref() == Some(&now) {
            return None;
        }
        *told = Some(now.clone());
        Some(now)
    }

    /// The text that lets a device in another network ask to be let in.
    pub fn invitation(&self) -> Option<Zeroizing<String>> {
        let internet = self.internet.as_ref()?;
        let (relay, addresses) = self.lan.reach();
        let invitation = Invitation {
            code: self.code()?,
            id: self.host.id.clone(),
            relay,
            token: internet.token.clone(),
            addresses,
        };
        invitation.text()
    }

    /// Call everybody in the next round.
    pub fn insist(&self) {
        for contact in self.host.contacts.lock().values_mut() {
            contact.called = None;
        }
    }

    /// Whether a call can wait: it was not there a moment ago, and it is not near.
    fn can_wait(&self, id: &str, contact: &Contact) -> bool {
        self.is_far()
            && contact.away
            && contact.called.is_some_and(|at| at.elapsed() < CALL_AGAIN)
            && !self.lan.is_nearby(id)
            && matches!(self.host.engine.reach_of(id), Ok(Some(_)))
    }

    /// Where it listens.
    pub fn port(&self) -> u16 {
        self.lan.port()
    }

    /// Where the other devices were the last time.
    pub fn known(&self) -> BTreeMap<String, SocketAddr> {
        self.lan.known()
    }

    /// Where they are inside of a VPN.
    pub fn vpn(&self) -> BTreeMap<String, VpnPlace> {
        self.lan.vpn()
    }

    /// Whether some device is reached through a VPN.
    pub fn uses_vpn(&self) -> bool {
        let vpn = self.lan.vpn();
        let peers = self.host.engine.peers().unwrap_or_default();
        peers
            .iter()
            .any(|p| vpn.get(&p.id).is_some_and(|v| v.used.is_some()))
    }

    /// Whether this device has an address of a VPN. On a phone it may be of its carrier.
    pub fn in_vpn(&self) -> bool {
        self.lan.addresses().into_iter().any(is_vpn)
    }

    /// The devices that are reached through a VPN and were not found in the last round.
    pub fn missed_in_vpn(&self) -> Vec<String> {
        let vpn = self.lan.vpn();
        self.devices()
            .into_iter()
            .filter(|(peer, contact)| {
                contact.away
                    && !self.lan.is_nearby(&peer.id)
                    && vpn.get(&peer.id).is_some_and(|v| v.used.is_some())
            })
            .map(|(peer, _)| peer.name)
            .collect()
    }

    /// Where this device is.
    pub fn addresses(&self) -> Vec<SocketAddr> {
        self.lan.addresses()
    }

    /// The other devices, with what is known of each.
    pub fn devices(&self) -> Vec<(Peer, Contact)> {
        let contacts = self.host.contacts.lock();
        let peers = self.host.engine.peers().unwrap_or_default();
        peers
            .into_iter()
            .map(|p| {
                let contact = contacts.get(&p.id).copied().unwrap_or_default();
                (p, contact)
            })
            .collect()
    }

    /// When any device was last in step (ms).
    pub fn last(&self) -> Option<i64> {
        let contacts = self.host.contacts.lock();
        contacts.values().filter_map(|c| c.synced).max()
    }

    /// Whether there are changes for a device that is likely to be there.
    pub fn has_news(&self) -> bool {
        self.devices().iter().any(|(peer, contact)| {
            let there = self.lan.is_nearby(&peer.id) || (contact.synced.is_some() && !contact.away);
            there && !contact.refused && self.host.engine.has_news_for(&peer.id).unwrap_or(false)
        })
    }

    /// Whether a device that was away is announcing itself.
    fn somebody_came(&self) -> bool {
        self.devices().iter().any(|(peer, contact)| {
            (contact.away || contact.synced.is_none())
                && !contact.refused
                && self.lan.is_nearby(&peer.id)
        })
    }

    /// Exchange changes with every device that is there (blocking).
    pub fn round(&self) -> PeerRound {
        let devices = self.devices();
        let results: Vec<_> = std::thread::scope(|scope| {
            let calls: Vec<_> = devices
                .iter()
                .filter(|(peer, contact)| !self.can_wait(&peer.id, contact))
                .map(|(peer, _)| scope.spawn(|| (peer.id.clone(), self.call(&peer.id))))
                .collect();
            calls.into_iter().filter_map(|c| c.join().ok()).collect()
        });
        let mut round = PeerRound::default();
        for (id, result) in results {
            let mut contacts = self.host.contacts.lock();
            let contact = contacts.entry(id).or_default();
            contact.called = Some(Instant::now());
            match result {
                Ok(report) => {
                    *contact = Contact {
                        synced: Some(notechest_core::now_millis()),
                        ..Contact::default()
                    };
                    round.reached = true;
                    round.report.sent += report.sent;
                    round.report.received += report.received;
                    round.report.missing_attachments = report.missing_attachments;
                }
                // It is calling here: the same is getting done.
                Err(CallError::Sync(SyncError::Busy)) => {}
                Err(CallError::Transport(TransportError::NotFound)) => contact.away = true,
                Err(CallError::Transport(e)) => {
                    tracing::info!("a device could not be reached: {e}");
                    contact.away = true;
                }
                Err(CallError::Sync(SyncError::Io(e))) => {
                    contact.refused = e.kind() == std::io::ErrorKind::PermissionDenied;
                    contact.away = !contact.refused;
                    tracing::info!("the connection with a device was cut: {e}");
                }
                Err(CallError::Sync(e)) => round.problem = Some(e),
            }
        }
        round
    }

    fn call(&self, id: &str) -> Result<Report, CallError> {
        let reach = self.host.engine.reach_of(id).map_err(CallError::Sync)?;
        let connection = self
            .lan
            .connect(id, reach.as_ref())
            .map_err(CallError::Transport)?;
        self.host
            .engine
            .sync_peer(id, &connection)
            .map_err(CallError::Sync)
    }

    /// Show a new code (blocking, slow on purpose).
    pub fn make_code(&self) -> SyncResult<()> {
        let code = LinkCode::generate()?;
        let key = code.key()?;
        // The old door has to close first.
        *self.host.code.lock() = None;
        let door = self.lan.open_door();
        *self.host.code.lock() = Some(Code {
            code,
            key,
            until: Instant::now() + CODE_LASTS,
            _door: door,
        });
        Ok(())
    }

    /// The code being shown.
    pub fn code(&self) -> Option<Zeroizing<String>> {
        let code = self.host.code.lock();
        let code = code.as_ref().filter(|c| c.until > Instant::now())?;
        Some(code.code.text())
    }

    /// Take the code back.
    pub fn hide_code(&self) {
        *self.host.code.lock() = None;
    }

    /// The name of a device that waits to be let in.
    pub fn asking(&self) -> Option<String> {
        self.host.asking.lock().as_ref().map(|a| a.name.clone())
    }

    /// The user's answer to the device that asks.
    pub fn decide(&self, yes: bool) {
        if let Some(asking) = self.host.asking.lock().as_ref() {
            let _ = asking.answer.send(yes);
        }
    }

    /// Stop syncing with a device (blocking).
    pub fn remove(&self, id: &str) -> SyncResult<()> {
        self.host.engine.remove_peer(id)
    }
}

enum CallError {
    Transport(TransportError),
    Sync(SyncError),
}

/// Read the address typed by the user, with or without the port.
pub fn parse_address(text: &str) -> Option<SocketAddr> {
    let text = text.trim();
    text.parse()
        .ok()
        .or_else(|| Some(SocketAddr::new(text.parse().ok()?, DEFAULT_PORT)))
}

/// A device that is not in the network yet has nothing to answer.
pub(crate) struct Nobody;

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

pub(crate) fn ask(
    lan: &Lan,
    entered: &Entered,
    name: &str,
    vault: Option<Uuid>,
) -> SyncResult<LinkAnswer> {
    let key = entered.code().key()?;
    let me = lan.id();
    let request = LinkRequest {
        name: name.to_owned(),
        vault,
    };
    let (from, answer) = lan
        .ask_to_link(&entered.target(), SEARCH, |to| {
            request.seal(&key, &me, to).ok()
        })
        .map_err(|e| match (&e, entered) {
            (TransportError::NotFound, Entered::Invitation(..)) => {
                say(t("sync.internet.error.not_found"))
            }
            _ => told(&e),
        })?;
    LinkAnswer::open(&key, &from, &me, &answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_may_come_without_its_port() {
        let port = |t: &str| parse_address(t).map(|a| a.port());
        assert_eq!(port(" 192.168.1.2 "), Some(DEFAULT_PORT));
        assert_eq!(port("192.168.1.2:5000"), Some(5000));
        assert_eq!(port("my-computer"), None);
        assert!(!device_name().is_empty());
    }

    #[test]
    fn an_invitation_survives_a_chat_and_nothing_else_is_one() {
        let code = LinkCode::generate().unwrap();
        let invitation = Invitation {
            code: code.text(),
            id: "abc".into(),
            relay: Some("https://relay.example/".into()),
            token: Some(Zeroizing::new("key".into())),
            addresses: vec![SocketAddr::from(([1, 2, 3, 4], 5))],
        };
        let mut text = invitation.text().unwrap().to_string();
        text.insert_str(40, "\n  ");
        let Ok(Entered::Invitation(read, invitation)) = Entered::parse(&text, "") else {
            panic!("not read");
        };
        assert_eq!(*read.text(), *code.text());
        assert_eq!(invitation.addresses[0].port(), 5);
        assert_eq!(**invitation.token.as_ref().unwrap(), "key");
        assert!(matches!(
            Entered::parse(&code.text(), ""),
            Ok(Entered::Code(_, None))
        ));
        assert!(Entered::parse(&code.text(), "somewhere").is_err());
        assert!(Entered::parse("notechest-link:junk", "").is_err());
    }

    /// Two devices with the code of the app: link, confirm and sync, in this computer.
    #[test]
    fn a_device_is_let_in_only_if_the_user_says_so() {
        use notechest_db::Database;
        use notechest_sync::RecoveryPhrase;

        let collection = || {
            let db = Database::open_in_memory().unwrap();
            let me = db.create_user("me", "Me", None, true).unwrap().id;
            (db, me)
        };
        let (db, me) = collection();
        let engine = Engine::start(&db, me, &RecoveryPhrase::generate().unwrap()).unwrap();
        let config = SyncLan {
            port: 0,
            ..new_identity(&engine).unwrap()
        };
        let hooks = Hooks {
            name: device_name(),
            busy: || false,
        };
        let net = Net::start(engine.clone(), &config, hooks).unwrap();
        assert!(net.code().is_none());
        let at = format!("127.0.0.1:{}", net.port());
        let lan = Lan::start(
            Config {
                secret: Lan::new_secret(),
                port: 0,
                known: BTreeMap::new(),
                vpn: BTreeMap::new(),
                discovery: false,
                internet: None,
            },
            Arc::new(Nobody),
        )
        .unwrap();
        for yes in [false, true] {
            net.make_code().unwrap();
            assert!(net.invitation().is_none(), "the internet is not in use");
            let entered = Entered::parse(&net.code().unwrap(), &at).unwrap();
            std::thread::sleep(Duration::from_millis(200));
            let answer = std::thread::scope(|scope| {
                let asked = scope.spawn(|| ask(&lan, &entered, &device_name(), None).unwrap());
                while net.asking().is_none() {
                    std::thread::sleep(Duration::from_millis(10));
                }
                assert_eq!(net.asking().unwrap(), device_name());
                net.decide(yes);
                asked.join().unwrap()
            });
            // The code is used up either way.
            assert!(net.code().is_none() && net.asking().is_none());
            assert_eq!(answer.accepted().is_ok(), yes);
            assert_eq!(net.devices().len(), usize::from(yes));
        }
        assert!(!net.has_news(), "it is not known to be there");
        let round = net.round();
        assert!(!round.reached && round.problem.is_none());
    }
}
