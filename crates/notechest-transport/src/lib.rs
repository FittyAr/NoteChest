//! Direct connections between a user's devices.
//!
//! [`Lan`] connects devices of the same local network over QUIC (`iroh`). Each device has an
//! identity, a key pair, that the connection verifies; who may connect is decided by the
//! [`Service`]. Nothing leaves the local network: there is no relay, no DNS, no port mapping
//! and no address outside the private ranges is used (see [`is_local`]).
//!
//! That changes only if the user asks for connections through the internet ([`Internet`]):
//! directly, or with the help of a relay of their own. No other server takes part, neither
//! those that `iroh` would use nor public DNS servers.
//!
//! Devices find each other with multicast DNS, which only announces the identity and the
//! addresses. Where multicast is blocked, a device is found where it was the last time, or
//! at an address the user types when linking.
//!
//! [`WebDav`] is a store (`notechest_sync::Store`) in a server of the user's choice.
//!
//! The runtime `iroh` needs is kept in here: everything public blocks, so call it from a
//! background thread.

mod lan;
mod webdav;

use std::io;
use std::net::{IpAddr, SocketAddr};

use thiserror::Error;

pub use lan::{
    Config, Connection, DEFAULT_PORT, Door, Internet, Lan, RelayState, Target, VpnPlace,
};
pub use webdav::{DavError, WebDav, is_unencrypted};

/// What the rest of the app does with a connection. Called from background threads.
pub trait Service: Send + Sync + 'static {
    /// Whether a device may sync.
    fn is_linked(&self, id: &str) -> bool;
    /// Answer a sync request of a linked device. `None` hangs up.
    fn answer(&self, id: &str, request: &[u8]) -> Option<Vec<u8>>;
    /// Answer a device that wants to be linked. It can take as long as the user needs to
    /// decide. `None` if it is not expected, or does not know the code.
    fn link(&self, id: &str, request: &[u8]) -> Option<Vec<u8>>;
}

/// Errors of the connections.
#[derive(Debug, Error)]
pub enum TransportError {
    /// The network could not be used.
    #[error("network: {0}")]
    Start(String),
    /// No device of the local network answered.
    #[error("no device was found")]
    NotFound,
    /// There are devices, but none accepts the code.
    #[error("no device accepts the code")]
    NotAccepted,
    /// The address is not one of a local network.
    #[error("not an address of the local network")]
    NotLocal,
    /// The address of the relay cannot be used: it needs `https://`, except in a local network.
    #[error("not the address of a relay")]
    BadRelay,
    /// The connection failed.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Whether an address belongs to a private network: the usual ranges, link-local ones and
/// 100.64.0.0/10, which private networks such as Tailscale use. Only IPv4 is used.
pub fn is_local(address: SocketAddr) -> bool {
    match address.ip().to_canonical() {
        IpAddr::V4(ip) => {
            ip.is_private() || ip.is_link_local() || ip.is_loopback() || is_vpn(address)
        }
        IpAddr::V6(_) => false,
    }
}

/// Whether an address is of 100.64.0.0/10, where Tailscale puts the devices of its networks.
/// Some mobile carriers use it too: only a connection that worked tells them apart.
pub fn is_vpn(address: SocketAddr) -> bool {
    match address.ip().to_canonical() {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            a == 100 && b & 0xC0 == 64
        }
        IpAddr::V6(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_private_addresses_are_local() {
        let local = |ip: &str| is_local(SocketAddr::new(ip.parse().unwrap(), 1));
        for ip in [
            "192.168.1.2",
            "10.0.0.1",
            "172.16.0.1",
            "169.254.1.1",
            "100.64.0.1",
            "127.0.0.1",
            "::ffff:10.0.0.1",
        ] {
            assert!(local(ip), "{ip}");
        }
        for ip in [
            "8.8.8.8",
            "172.32.0.1",
            "100.128.0.1",
            "2001:db8::1",
            "0.0.0.0",
        ] {
            assert!(!local(ip), "{ip}");
        }
    }

    #[test]
    fn a_vpn_is_not_any_private_network() {
        let vpn = |ip: &str| is_vpn(SocketAddr::new(ip.parse().unwrap(), 1));
        assert!(vpn("100.64.0.1") && vpn("100.127.255.1") && vpn("::ffff:100.100.1.1"));
        assert!(!vpn("100.63.0.1") && !vpn("100.128.0.1") && !vpn("192.168.1.2"));
    }
}
