//! Devices in the same local network and, if the user wants, anywhere else.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::future::Future;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6};
use std::sync::Arc;
use std::time::{Duration, Instant};

use iroh::dns::DnsResolver;
use iroh::endpoint::{
    BindOpts, ConnectionError, PortmapperConfig, QuicTransportConfig, VarInt, presets,
};
use iroh::tls::CaTlsConfig;
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMap, RelayMode, RelayUrl, SecretKey, TransportAddr,
    Watcher as _,
};
use n0_future::StreamExt as _;
use notechest_sync::{Link, Reach};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use swarm_discovery::{Discoverer, DropGuard, IpClass};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Runtime;
use tokio::sync::Semaphore;
use tokio::task::AbortHandle;
use zeroize::Zeroizing;

use crate::{Service, TransportError, is_local, is_vpn};

/// The port to prefer, so that a firewall can be told about it. UDP to sync; TCP only while
/// a code is shown.
pub const DEFAULT_PORT: u16 = 51927;
/// How many more times a port in use is tried, ten times a second.
const PORT_TRIES: u32 = 10;

/// Protocols. A new version of the messages gets a new name.
const SYNC: &[u8] = b"notechest/sync/1";
const LINK: &[u8] = b"notechest/link/1";
/// What the devices of NoteChest are called in multicast DNS.
const SERVICE_NAME: &str = "notechest";
/// How often devices ask who is there. The default (0.7 s) is a lot of chatter for this.
const CADENCE: Duration = Duration::from_secs(5);

const CONNECT: Duration = Duration::from_secs(5);
/// The same through the internet, where a relay may have to introduce the devices.
const CONNECT_FAR: Duration = Duration::from_secs(12);
/// An answer may be a large attachment over a slow Wi-Fi.
const ANSWER: Duration = Duration::from_secs(120);
/// The user of the other device has to confirm.
const DECISION: Duration = Duration::from_secs(180);
const IDLE: Duration = Duration::from_secs(20);
/// Largest message accepted from a linked device, and from a stranger.
const MAX_MESSAGE: usize = 1024 * 1024 * 1024;
const MAX_LINK_MESSAGE: usize = 1024 * 1024;
/// Connections served at once.
const MAX_CONNECTIONS: usize = 32;
/// Why a connection was closed.
const NOT_LINKED: VarInt = VarInt::from_u32(1);
const BYE: VarInt = VarInt::from_u32(0);

/// Connections with devices outside of the local network.
#[derive(Clone, Default)]
pub struct Internet {
    /// Address of the user's relay. Without it, only a device with a public address (or a
    /// router that gives it one) can be called.
    pub relay: Option<String>,
    /// What the relay asks for to be used, if it does.
    pub token: Option<Zeroizing<String>>,
}

impl std::fmt::Debug for Internet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Internet(..)")
    }
}

impl Internet {
    /// The address of the relay as it will be used.
    pub fn relay_url(&self) -> Result<Option<String>, TransportError> {
        Ok(self.url()?.map(|u| u.to_string()))
    }

    fn url(&self) -> Result<Option<RelayUrl>, TransportError> {
        let relay = self.relay.as_deref().filter(|r| !r.trim().is_empty());
        relay
            .map(|r| {
                // Without `https://` before it, one word is more likely a slip than a name.
                if !r.contains(['.', ':']) {
                    return Err(TransportError::BadRelay);
                }
                crate::webdav::parse(r)
                    .map(RelayUrl::from)
                    .map_err(|_| TransportError::BadRelay)
            })
            .transpose()
    }
}

/// How the relay is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelayState {
    /// It can be used.
    Connected,
    /// It cannot be reached, for now.
    Away,
    /// It does not let this device in.
    Refused,
}

/// Where to look for the device that shows a code.
#[derive(Clone, Debug)]
pub enum Target {
    /// Among those nearby.
    Nearby,
    /// At an address of the local network.
    Address(SocketAddr),
    /// Through the internet.
    Far {
        /// Its identity.
        id: String,
        /// Its relay.
        relay: Option<String>,
        /// Its public addresses.
        addresses: Vec<SocketAddr>,
    },
}

/// How to start [`Lan`].
#[derive(Clone)]
pub struct Config {
    /// Secret of the device's identity.
    pub secret: Zeroizing<[u8; 32]>,
    /// Port to use; another one if it is taken.
    pub port: u16,
    /// Where devices were the last time.
    pub known: BTreeMap<String, SocketAddr>,
    /// Where they are inside of a VPN.
    pub vpn: BTreeMap<String, VpnPlace>,
    /// Announce this device and look for others with multicast DNS.
    pub discovery: bool,
    /// Also use the internet.
    pub internet: Option<Internet>,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("port", &self.port)
            .field("discovery", &self.discovery)
            .finish_non_exhaustive()
    }
}

/// Where a device is inside of a VPN such as Tailscale. Kept apart from the last place: at home
/// that is one of the local network, which is of no use elsewhere.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VpnPlace {
    /// What it announced the last time it was near.
    #[serde(default)]
    pub seen: BTreeSet<SocketAddr>,
    /// Where a connection worked: this device is reached through the VPN.
    #[serde(default)]
    pub used: Option<SocketAddr>,
}

#[derive(Default)]
struct Places {
    /// Announced now.
    nearby: BTreeMap<EndpointId, BTreeSet<SocketAddr>>,
    /// Where a connection worked last.
    known: BTreeMap<String, SocketAddr>,
    vpn: BTreeMap<String, VpnPlace>,
}

impl Places {
    /// A device announced itself at these addresses.
    fn announced(&mut self, id: EndpointId, found: BTreeSet<SocketAddr>) {
        let vpn: BTreeSet<_> = found.iter().copied().filter(|a| is_vpn(*a)).collect();
        // Without any, its VPN may just be off.
        if !vpn.is_empty() {
            self.vpn.entry(id.to_string()).or_default().seen = vpn;
        }
        if found.is_empty() {
            self.nearby.remove(&id);
        } else {
            self.nearby.insert(id, found);
        }
    }

    /// A connection with a device works at this address.
    fn worked(&mut self, id: String, address: SocketAddr) {
        if is_vpn(address) {
            self.vpn.entry(id.clone()).or_default().used = Some(address);
        }
        self.known.insert(id, address);
    }

    /// Where a device may be, without leaving the private networks.
    fn of(&self, id: EndpointId) -> BTreeSet<SocketAddr> {
        let name = id.to_string();
        let mut all = self.nearby.get(&id).cloned().unwrap_or_default();
        all.extend(self.known.get(&name));
        if let Some(vpn) = self.vpn.get(&name) {
            all.extend(vpn.seen.iter().chain(&vpn.used));
        }
        all
    }
}

/// This device in the local network. Dropping it closes everything.
pub struct Lan {
    endpoint: Endpoint,
    places: Arc<Mutex<Places>>,
    /// Whether the internet may be used.
    far: bool,
    relay: Option<String>,
    /// Always `Some` until dropped.
    runtime: Option<Runtime>,
}

impl std::fmt::Debug for Lan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Lan(..)")
    }
}

fn timed_out() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "the other device does not answer")
}

fn start_error(e: impl std::fmt::Display) -> TransportError {
    TransportError::Start(e.to_string())
}

async fn bind(config: &Config, port: u16) -> Result<Endpoint, TransportError> {
    let quic = QuicTransportConfig::builder()
        .keep_alive_interval(IDLE / 4)
        .max_idle_timeout(Some(IDLE.try_into().map_err(start_error)?))
        .build();
    let builder = Endpoint::builder(presets::Minimal)
        .clear_address_lookup()
        .secret_key(SecretKey::from_bytes(&config.secret))
        .alpns(vec![SYNC.to_vec(), LINK.to_vec()])
        .transport_config(quic)
        .clear_ip_transports()
        // It would ask public servers when the ones of the system fail.
        .dns_resolver(
            DnsResolver::builder()
                .with_system_defaults()
                .disable_fallback()
                .build(),
        )
        .bind_addr(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port))
        .map_err(start_error)?;
    let builder = match &config.internet {
        None => builder
            .relay_mode(RelayMode::Disabled)
            .portmapper_config(PortmapperConfig::Disabled),
        Some(internet) => {
            let relay = match internet.url()? {
                None => RelayMode::Disabled,
                Some(url) => {
                    let map = RelayMap::from(url);
                    RelayMode::Custom(match &internet.token {
                        Some(token) => map.with_auth_token(token.as_str()),
                        None => map,
                    })
                }
            };
            builder
                .relay_mode(relay)
                // Home servers often have certificates of their own.
                .ca_tls_config(CaTlsConfig::system())
                // Not every network has it.
                .bind_addr_with_opts(
                    SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, port, 0, 0),
                    BindOpts::default().set_is_required(false),
                )
                .map_err(start_error)?
        }
    };
    builder.bind().await.map_err(start_error)
}

/// Whether an address makes sense outside of the local network.
fn is_public(address: SocketAddr) -> bool {
    match address.ip().to_canonical() {
        IpAddr::V4(ip) => {
            !(is_local(address)
                || ip.is_unspecified()
                || ip.is_broadcast()
                || ip.is_multicast()
                || ip.octets()[0] == 0)
        }
        // The only ones in use for the public.
        IpAddr::V6(ip) => ip.segments()[0] & 0xE000 == 0x2000,
    }
}

fn local_addresses(endpoint: &EndpointAddr) -> Vec<SocketAddr> {
    endpoint
        .ip_addrs()
        .copied()
        .filter(|a| is_local(*a) && !a.ip().is_loopback())
        .collect()
}

impl Lan {
    /// A new secret for [`Config::secret`].
    pub fn new_secret() -> Zeroizing<[u8; 32]> {
        Zeroizing::new(SecretKey::generate().to_bytes())
    }

    /// The identity that belongs to a secret.
    pub fn id_of(secret: &[u8; 32]) -> String {
        SecretKey::from_bytes(secret).public().to_string()
    }

    /// Start listening.
    pub fn start(config: Config, service: Arc<dyn Service>) -> Result<Self, TransportError> {
        let relay = match &config.internet {
            Some(internet) => internet.relay_url()?,
            None => None,
        };
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("notechest-lan")
            .enable_all()
            .build()?;
        let endpoint = runtime.block_on(async {
            let mut tries = 0;
            loop {
                match bind(&config, config.port).await {
                    // One that was just closed may take a moment to leave the port, and the
                    // others know this one.
                    Err(_) if config.port != 0 && tries < PORT_TRIES => {
                        tries += 1;
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                    Err(e) if config.port != 0 => {
                        tracing::info!("port {} cannot be used: {e}", config.port);
                        return bind(&config, 0).await;
                    }
                    other => return other,
                }
            }
        })?;
        let far = config.internet.is_some();
        let places = Arc::new(Mutex::new(Places {
            nearby: BTreeMap::new(),
            known: config.known,
            vpn: config.vpn,
        }));
        runtime.spawn(serve(endpoint.clone(), service, places.clone(), far));
        if config.discovery {
            runtime.spawn(look_around(endpoint.clone(), places.clone()));
        }
        Ok(Self {
            endpoint,
            places,
            far,
            relay,
            runtime: Some(runtime),
        })
    }

    fn run<T>(&self, f: impl Future<Output = T>) -> Result<T, io::Error> {
        let runtime = self
            .runtime
            .as_ref()
            .ok_or_else(|| io::Error::other("closed"))?;
        Ok(runtime.block_on(f))
    }

    /// The identity of this device.
    pub fn id(&self) -> String {
        self.endpoint.id().to_string()
    }

    /// Where this device can be reached in its local networks.
    pub fn addresses(&self) -> Vec<SocketAddr> {
        local_addresses(&self.endpoint.addr())
    }

    /// The port in use.
    pub fn port(&self) -> u16 {
        self.endpoint
            .bound_sockets()
            .iter()
            .find(|a| a.is_ipv4())
            .map_or(0, |a| a.port())
    }

    /// Whether a device is announcing itself.
    pub fn is_nearby(&self, id: &str) -> bool {
        id.parse()
            .is_ok_and(|id: EndpointId| self.places.lock().nearby.contains_key(&id))
    }

    /// Where devices were the last time, for [`Config::known`].
    pub fn known(&self) -> BTreeMap<String, SocketAddr> {
        self.places.lock().known.clone()
    }

    /// Where devices are inside of a VPN, for [`Config::vpn`].
    pub fn vpn(&self) -> BTreeMap<String, VpnPlace> {
        self.places.lock().vpn.clone()
    }

    /// Where this device can be reached from outside of its networks: its relay and its
    /// public addresses.
    pub fn reach(&self) -> (Option<String>, Vec<SocketAddr>) {
        if !self.far {
            return (None, Vec::new());
        }
        let me = self.endpoint.addr();
        let mut addresses: Vec<_> = me.ip_addrs().copied().filter(|a| is_public(*a)).collect();
        addresses.sort();
        // Also while the relay is away: it is where to meet once it is back.
        (self.relay.clone(), addresses)
    }

    /// How the relay is doing, if there is one.
    pub fn relay_state(&self) -> Option<RelayState> {
        let status = self.endpoint.home_relay_status().get();
        let relay = status.first()?;
        Some(if relay.is_connected() {
            RelayState::Connected
        } else if relay.auth_denied_reason().is_some() {
            RelayState::Refused
        } else {
            RelayState::Away
        })
    }

    /// Connect to a linked device: where it was seen in the local network, or where it said
    /// it can be reached from outside.
    pub fn connect(
        &self,
        id: &str,
        reach: Option<&Reach>,
    ) -> Result<Connection<'_>, TransportError> {
        let peer: EndpointId = id.parse().map_err(|_| TransportError::NotFound)?;
        let addresses = self.places.lock().of(peer);
        let far = if self.far {
            far_places_of(reach, self.relay.as_deref())
        } else {
            Vec::new()
        };
        let to = near_places(&addresses).chain(far).collect();
        let (connection, address) = self.run(dial(&self.endpoint, peer, to, SYNC))??;
        if let Some(address) = address {
            self.places.lock().worked(id.to_owned(), address);
        }
        Ok(Connection {
            lan: self,
            inner: connection,
        })
    }

    /// Say who this is to devices that ask for it at our address, while linking: those that
    /// cannot find us with multicast only know the address the user typed.
    pub fn open_door(&self) -> Option<Door> {
        let port = self.port();
        let id = self.id();
        let task = async move {
            let mut tries = 0;
            let listener = loop {
                match TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).await {
                    Ok(listener) => break listener,
                    // The previous door may still be closing.
                    Err(_) if tries < 10 => tokio::time::sleep(Duration::from_millis(100)).await,
                    Err(e) => return tracing::warn!("linking by address is not possible: {e}"),
                }
                tries += 1;
            };
            loop {
                let Ok((mut stream, from)) = listener.accept().await else {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                };
                if is_local(from) {
                    let _ = tokio::time::timeout(CONNECT, stream.write_all(id.as_bytes())).await;
                }
            }
        };
        let handle = self.runtime.as_ref()?.spawn(task).abort_handle();
        Some(Door(handle))
    }

    /// Look for the device that shows a code.
    /// `request` makes the message for a device. Returns its identity and its answer, which
    /// waits for its user.
    pub fn ask_to_link(
        &self,
        at: &Target,
        patience: Duration,
        request: impl Fn(&str) -> Option<Vec<u8>>,
    ) -> Result<(String, Vec<u8>), TransportError> {
        match at {
            Target::Address(a) if !is_local(*a) => return Err(TransportError::NotLocal),
            Target::Far { .. } if !self.far => return Err(TransportError::NotFound),
            _ => {}
        }
        let start = Instant::now();
        let mut tried = HashSet::new();
        loop {
            let found: Vec<(EndpointId, Vec<TransportAddr>)> = match at {
                Target::Address(at) => {
                    let id = self.run(who_is_at(*at))??;
                    vec![(id, vec![TransportAddr::Ip(*at)])]
                }
                Target::Nearby => {
                    let places = self.places.lock();
                    let nearby = places.nearby.iter();
                    nearby
                        .map(|(id, a)| (*id, near_places(a).collect()))
                        .collect()
                }
                Target::Far {
                    id,
                    relay,
                    addresses,
                } => {
                    let id = id.parse().map_err(|_| TransportError::NotFound)?;
                    vec![(id, far_places(relay.as_deref(), addresses))]
                }
            };
            for (id, addresses) in found {
                if !tried.insert(id) {
                    continue;
                }
                let name = id.to_string();
                let Some(message) = request(&name) else {
                    continue;
                };
                match self.run(ask_one(&self.endpoint, id, addresses, &message))? {
                    Ok((answer, address)) if !answer.is_empty() => {
                        if let Some(address) = address {
                            self.places.lock().worked(name.clone(), address);
                        }
                        return Ok((name, answer));
                    }
                    Ok(_) => {}
                    Err(e) => {
                        tracing::info!("a device nearby did not answer: {e}");
                        // It may have been a lost packet.
                        if start.elapsed() < patience {
                            tried.remove(&id);
                        }
                    }
                }
            }
            if matches!(at, Target::Address(_)) || start.elapsed() >= patience {
                return Err(if tried.is_empty() {
                    TransportError::NotFound
                } else {
                    TransportError::NotAccepted
                });
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    }
}

impl Drop for Lan {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            let endpoint = self.endpoint.clone();
            runtime.block_on(async {
                let _ = tokio::time::timeout(Duration::from_secs(1), endpoint.close()).await;
            });
            runtime.shutdown_background();
        }
    }
}

/// See [`Lan::open_door`]. Dropping it closes the door.
#[derive(Debug)]
pub struct Door(AbortHandle);

impl Drop for Door {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// A connection to a linked device.
pub struct Connection<'a> {
    lan: &'a Lan,
    inner: iroh::endpoint::Connection,
}

impl std::fmt::Debug for Connection<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Connection(..)")
    }
}

impl Connection<'_> {
    /// Whether what is sent goes through a relay. It may change to a direct way later.
    pub fn is_relayed(&self) -> bool {
        self.inner
            .paths()
            .iter()
            .any(|p| p.is_selected() && matches!(p.remote_addr(), TransportAddr::Relay(_)))
    }
}

impl Link for Connection<'_> {
    fn ask(&self, request: &[u8]) -> io::Result<Vec<u8>> {
        self.lan
            .run(exchange(&self.inner, request, MAX_MESSAGE, ANSWER))?
    }
}

impl Drop for Connection<'_> {
    fn drop(&mut self) {
        self.inner.close(BYE, b"");
    }
}

// ── in the runtime ───────────────────────────────────────────────────────────

/// Announce this device and find the others, for as long as the task runs.
///
/// The questions go out through every local interface. The system would choose one: none
/// without a default route (a network without internet), or the wrong one with a VPN or
/// virtual machines.
async fn look_around(endpoint: Endpoint, places: Arc<Mutex<Places>>) {
    let mut changes = endpoint.watch_addr().stream();
    let mut current = Vec::new();
    let mut running: Option<DropGuard> = None;
    while let Some(now) = changes.next().await {
        let mut addresses = local_addresses(&now);
        addresses.sort();
        addresses.dedup();
        if addresses == current {
            continue;
        }
        // The old one has to leave the port before the new one asks.
        drop(running.take());
        places.lock().nearby.clear();
        if !addresses.is_empty() {
            match discover(endpoint.id(), &addresses, places.clone()) {
                Ok(guard) => running = Some(guard),
                // Known addresses still work.
                Err(e) => tracing::warn!("devices nearby cannot be found: {e}"),
            }
        }
        current = addresses;
    }
}

fn discover(
    me: EndpointId,
    addresses: &[SocketAddr],
    places: Arc<Mutex<Places>>,
) -> Result<DropGuard, Box<swarm_discovery::SpawnError>> {
    let interfaces: BTreeSet<Ipv4Addr> = addresses
        .iter()
        .filter_map(|a| match a.ip() {
            IpAddr::V4(ip) => Some(ip),
            IpAddr::V6(_) => None,
        })
        .collect();
    // The usual form of an identity is too long for a name in DNS.
    let mut discoverer = Discoverer::new_interactive(SERVICE_NAME.into(), me.to_z32())
        .with_cadence(CADENCE)
        .with_ip_class(IpClass::V4Only)
        .with_multicast_interfaces_v4(interfaces.into_iter().collect())
        .with_callback(move |id, peer| {
            let Ok(id) = EndpointId::from_z32(id) else {
                return;
            };
            if id == me {
                return;
            }
            let found = peer
                .addrs()
                .iter()
                .map(|a| SocketAddr::from(*a))
                .filter(|a| is_local(*a) && !a.ip().is_loopback())
                .collect();
            places.lock().announced(id, found);
        });
    for address in addresses {
        discoverer = discoverer.with_addrs(address.port(), [address.ip()]);
    }
    discoverer
        .spawn(&tokio::runtime::Handle::current())
        .map_err(Box::new)
}

async fn who_is_at(address: SocketAddr) -> Result<EndpointId, TransportError> {
    let read = async {
        let stream = TcpStream::connect(address).await?;
        let mut id = String::new();
        stream.take(64).read_to_string(&mut id).await?;
        io::Result::Ok(id)
    };
    tokio::time::timeout(CONNECT, read)
        .await
        .ok()
        .and_then(Result::ok)
        .and_then(|id| id.parse().ok())
        .ok_or(TransportError::NotFound)
}

fn near_places(addresses: &BTreeSet<SocketAddr>) -> impl Iterator<Item = TransportAddr> + '_ {
    let local = addresses.iter().filter(|a| is_local(**a));
    local.map(|a| TransportAddr::Ip(*a))
}

/// Where a linked device can be in other networks. One that has not said its relay, because it
/// was turned on when the two could no longer talk, is looked for at `ours`: people have one
/// for all their devices.
fn far_places_of(reach: Option<&Reach>, ours: Option<&str>) -> Vec<TransportAddr> {
    let relay = reach.and_then(|r| r.relay.as_deref()).or(ours);
    far_places(relay, reach.map_or(&[], |r| &r.addresses))
}

fn far_places(relay: Option<&str>, addresses: &[SocketAddr]) -> Vec<TransportAddr> {
    let relay = relay.and_then(|r| crate::webdav::parse(r).ok());
    let relay = relay.map(|r| TransportAddr::Relay(RelayUrl::from(r)));
    let public = addresses.iter().filter(|a| is_public(**a));
    relay
        .into_iter()
        .chain(public.map(|a| TransportAddr::Ip(*a)))
        .collect()
}

/// Returns the connection, and the address in use if it is of the local network.
async fn dial(
    endpoint: &Endpoint,
    peer: EndpointId,
    places: Vec<TransportAddr>,
    protocol: &[u8],
) -> Result<(iroh::endpoint::Connection, Option<SocketAddr>), TransportError> {
    if places.is_empty() {
        return Err(TransportError::NotFound);
    }
    let near = places
        .iter()
        .all(|p| matches!(p, TransportAddr::Ip(a) if is_local(*a)));
    let patience = if near { CONNECT } else { CONNECT_FAR };
    let to = EndpointAddr::from_parts(peer, places);
    let connection = tokio::time::timeout(patience, endpoint.connect(to, protocol))
        .await
        .map_err(|_| TransportError::NotFound)?
        .map_err(|e| {
            tracing::debug!("connecting: {e:#}");
            TransportError::NotFound
        })?;
    let paths = connection.paths();
    let address = paths
        .iter()
        .filter(|p| p.is_selected())
        .find_map(|p| match p.remote_addr() {
            TransportAddr::Ip(address) if is_local(*address) => Some(*address),
            _ => None,
        });
    Ok((connection, address))
}

async fn exchange(
    connection: &iroh::endpoint::Connection,
    request: &[u8],
    limit: usize,
    patience: Duration,
) -> io::Result<Vec<u8>> {
    let talk = async {
        let (mut send, mut receive) = connection.open_bi().await.map_err(closed)?;
        send.write_all(request).await.map_err(io::Error::from)?;
        send.finish().map_err(io::Error::other)?;
        receive.read_to_end(limit).await.map_err(io::Error::other)
    };
    match tokio::time::timeout(patience, talk).await {
        Ok(Ok(answer)) => Ok(answer),
        Ok(Err(e)) => Err(connection.close_reason().map_or(e, closed)),
        Err(_) => Err(timed_out()),
    }
}

/// A refusal is told apart: this device is not linked there (any more).
fn closed(reason: ConnectionError) -> io::Error {
    match reason {
        ConnectionError::ApplicationClosed(c) if c.error_code == NOT_LINKED => {
            io::Error::new(io::ErrorKind::PermissionDenied, "not linked")
        }
        other => io::Error::other(other),
    }
}

async fn ask_one(
    endpoint: &Endpoint,
    id: EndpointId,
    places: Vec<TransportAddr>,
    message: &[u8],
) -> Result<(Vec<u8>, Option<SocketAddr>), TransportError> {
    let (connection, address) = dial(endpoint, id, places, LINK).await?;
    let answer = exchange(&connection, message, MAX_LINK_MESSAGE, DECISION).await;
    connection.close(BYE, b"");
    Ok((answer?, address))
}

async fn serve(
    endpoint: Endpoint,
    service: Arc<dyn Service>,
    places: Arc<Mutex<Places>>,
    far: bool,
) {
    let places_left = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    while let Some(incoming) = endpoint.accept().await {
        let from = match incoming.remote_addr() {
            iroh::endpoint::IncomingAddr::Ip(from) if is_local(from) => Some(from),
            _ if far => None,
            _ => {
                incoming.ignore();
                continue;
            }
        };
        let Ok(place) = places_left.clone().try_acquire_owned() else {
            incoming.refuse();
            continue;
        };
        let (service, places) = (service.clone(), places.clone());
        tokio::spawn(async move {
            let _place = place;
            let connection = match tokio::time::timeout(CONNECT, incoming).await {
                Ok(Ok(connection)) => connection,
                Ok(Err(e)) => return tracing::debug!("incoming connection: {e:#}"),
                Err(_) => return,
            };
            if connection.alpn() == LINK {
                answer_link(&connection, service).await;
            } else {
                answer_sync(&connection, service, places, from).await;
            }
        });
    }
}

async fn answer_link(connection: &iroh::endpoint::Connection, service: Arc<dyn Service>) {
    let id = connection.remote_id().to_string();
    let talk = async {
        let (mut send, mut receive) = tokio::time::timeout(CONNECT_FAR, connection.accept_bi())
            .await
            .map_err(|_| timed_out())?
            .map_err(closed)?;
        // Strangers may not hold one of the few connections for long.
        let request = tokio::time::timeout(CONNECT_FAR, receive.read_to_end(MAX_LINK_MESSAGE))
            .await
            .map_err(|_| timed_out())?
            .map_err(io::Error::other)?;
        let answer = tokio::task::spawn_blocking(move || service.link(&id, &request));
        let answer = answer.await.map_err(io::Error::other)?.unwrap_or_default();
        send.write_all(&answer).await.map_err(io::Error::from)?;
        send.finish().map_err(io::Error::other)?;
        // The other side closes once it has read the answer.
        connection.closed().await;
        io::Result::Ok(())
    };
    if !matches!(tokio::time::timeout(DECISION, talk).await, Ok(Ok(()))) {
        connection.close(BYE, b"");
    }
}

async fn answer_sync(
    connection: &iroh::endpoint::Connection,
    service: Arc<dyn Service>,
    places: Arc<Mutex<Places>>,
    from: Option<SocketAddr>,
) {
    let id = connection.remote_id().to_string();
    if !service.is_linked(&id) {
        connection.close(NOT_LINKED, b"");
        // Leave time for the reason to arrive.
        connection.closed().await;
        return;
    }
    if let Some(from) = from {
        places.lock().worked(id.clone(), from);
    }
    // One request at a time, in order.
    while let Ok((mut send, mut receive)) = connection.accept_bi().await {
        let Ok(request) = receive.read_to_end(MAX_MESSAGE).await else {
            break;
        };
        let (service, id) = (service.clone(), id.clone());
        let answer = tokio::task::spawn_blocking(move || service.answer(&id, &request)).await;
        let Ok(Some(answer)) = answer else {
            connection.close(BYE, b"");
            break;
        };
        if send.write_all(&answer).await.is_err() || send.finish().is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_place_in_a_vpn_survives_a_visit_home() {
        let id = SecretKey::from_bytes(&[7; 32]).public();
        let at = |a: &str| a.parse::<SocketAddr>().unwrap();
        let (home, vpn, carrier) = (at("192.168.1.6:9"), at("100.100.1.1:9"), at("100.70.0.3:9"));
        let mut places = Places::default();
        places.worked(id.to_string(), vpn);
        places.announced(id, BTreeSet::from([home, carrier]));
        places.worked(id.to_string(), home);
        places.announced(id, BTreeSet::new());
        // Out of home, in a new run of the app.
        let later = Places {
            known: places.known,
            vpn: places.vpn,
            ..Places::default()
        };
        assert_eq!(later.of(id), BTreeSet::from([home, vpn, carrier]));
        assert_eq!(later.vpn[&id.to_string()].used, Some(vpn));
    }

    #[test]
    fn a_device_without_a_known_relay_is_looked_for_at_ours() {
        let relay = |url: &str| far_places(Some(url), &[]);
        let (ours, theirs) = ("https://ours.example/", "https://theirs.example/");
        assert_eq!(far_places_of(None, Some(ours)), relay(ours));
        assert!(far_places_of(None, None).is_empty());
        let mut reach = Reach::default();
        assert_eq!(far_places_of(Some(&reach), Some(ours)), relay(ours));
        reach.relay = Some(theirs.into());
        assert_eq!(far_places_of(Some(&reach), Some(ours)), relay(theirs));
    }
}
