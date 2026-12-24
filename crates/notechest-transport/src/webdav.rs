//! A WebDAV server (Nextcloud, Apache, nginx, a NAS…) as the place where devices leave their
//! objects.
//!
//! Only the basics of the protocol are used: list, read, write, delete and make a folder.
//! Conditional writes and locks are not, as servers differ on them and the engine does not
//! need them. The server sees encrypted files, when they change, and how big they are.

use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use base64::Engine as _;
use notechest_sync::{Store, is_object_path};
use thiserror::Error;
use ureq::http::{Method, Request, Response, header};
use ureq::tls::{RootCerts, TlsConfig};
use ureq::{Agent, Body};
use url::{Host, Url};
use zeroize::Zeroizing;

const USER_AGENT: &str = concat!("NoteChest/", env!("CARGO_PKG_VERSION"));
const CONNECT: Duration = Duration::from_secs(15);
const ANSWER: Duration = Duration::from_secs(60);
/// For a large attachment over a slow connection.
const TRANSFER: Duration = Duration::from_secs(10 * 60);
/// A server is not trusted: this bounds the memory it can make us use.
const MAX_FILE: u64 = 1024 * 1024 * 1024;
const MAX_LIST: u64 = 64 * 1024 * 1024;
const VAULT_FILE: &str = "vault.json";
const PROPFIND: &str = r#"<?xml version="1.0" encoding="utf-8"?><propfind xmlns="DAV:"><prop><resourcetype/></prop></propfind>"#;

/// What went wrong with a server, inside of an [`io::Error`] (see [`DavError::of`]).
#[derive(Debug, Error)]
pub enum DavError {
    /// The address does not parse.
    #[error("not a web address")]
    BadAddress,
    /// Without encryption, the password and the traffic can be read on the way: it is only
    /// accepted in a local network.
    #[error("the address must start with https://")]
    Unencrypted,
    /// The user name or the password is wrong.
    #[error("the server does not accept the user name or the password")]
    Login,
    /// The user may not do this there.
    #[error("the server does not allow it")]
    Forbidden,
    /// There is no such folder.
    #[error("the folder is not in the server")]
    Missing,
    /// There is something else at the address.
    #[error("there is no WebDAV folder at that address")]
    NotDav,
    /// The server sends to another address. It is not followed, because the password would
    /// go with it.
    #[error("the server moved to {0}")]
    Moved(String),
    /// The space of the user is full.
    #[error("the server has no space left")]
    Full,
    /// The server does not take files this big.
    #[error("the file is too large for the server")]
    TooLarge,
    /// The certificate of the server is not valid.
    #[error("the certificate of the server is not trusted")]
    Certificate,
    /// The server did not answer.
    #[error("the server cannot be reached: {0}")]
    Unreachable(String),
    /// Any other answer.
    #[error("the server answered with error {0}")]
    Status(u16),
}

impl DavError {
    /// The error of the server in an [`io::Error`], if it is one.
    pub fn of(e: &io::Error) -> Option<&Self> {
        e.get_ref()?.downcast_ref()
    }

    fn of_status(status: u16) -> Self {
        match status {
            401 => Self::Login,
            403 => Self::Forbidden,
            404 | 409 => Self::Missing,
            405 | 501 => Self::NotDav,
            413 => Self::TooLarge,
            507 => Self::Full,
            other => Self::Status(other),
        }
    }
}

impl From<DavError> for io::Error {
    fn from(e: DavError) -> Self {
        Self::other(e)
    }
}

/// Parse an address as people type them. The folder it names ends in `/`.
pub(crate) fn parse(address: &str) -> Result<Url, DavError> {
    let address = address.trim();
    let full = if address.contains("://") {
        address.to_owned()
    } else {
        format!("https://{address}")
    };
    let mut url = Url::parse(&full).map_err(|_| DavError::BadAddress)?;
    let web = matches!(url.scheme(), "https" | "http");
    // A password in the address would be shown and kept as it is.
    if !web || url.host().is_none() || !url.username().is_empty() || url.password().is_some() {
        return Err(DavError::BadAddress);
    }
    if url.scheme() == "http" && !is_near(&url) {
        return Err(DavError::Unencrypted);
    }
    url.set_query(None);
    url.set_fragment(None);
    if !url.path().ends_with('/') {
        url.set_path(&format!("{}/", url.path()));
    }
    Ok(url)
}

/// Whether the address can only be one of a local network.
fn is_near(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(ip)) => crate::is_local(SocketAddr::new(ip.into(), 0)),
        Some(Host::Ipv6(ip)) => {
            ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local()
        }
        Some(Host::Domain(name)) => {
            !name.contains('.')
                || [".local", ".lan", ".home.arpa", ".localhost"]
                    .iter()
                    .any(|end| name.ends_with(end))
        }
        None => false,
    }
}

/// Whether an address would be used without encryption, which the user has to accept.
pub fn is_unencrypted(address: &str) -> bool {
    parse(address).is_ok_and(|url| url.scheme() == "http")
}

/// A folder in a WebDAV server.
pub struct WebDav {
    agent: Agent,
    root: Url,
    login: Zeroizing<String>,
}

impl std::fmt::Debug for WebDav {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebDav").finish_non_exhaustive()
    }
}

impl WebDav {
    /// Use a folder. Nothing is asked to the server yet.
    pub fn new(address: &str, user: &str, password: &str) -> io::Result<Self> {
        let root = parse(address)?;
        let agent = Agent::config_builder()
            .timeout_connect(Some(CONNECT))
            .timeout_recv_response(Some(ANSWER))
            .timeout_send_body(Some(TRANSFER))
            .timeout_recv_body(Some(TRANSFER))
            .http_status_as_error(false)
            .allow_non_standard_methods(true)
            // The password only goes where the user said.
            .max_redirects(0)
            .tls_config(
                TlsConfig::builder()
                    .root_certs(RootCerts::PlatformVerifier)
                    .build(),
            )
            .user_agent(USER_AGENT)
            .build()
            .into();
        let pair = Zeroizing::new(format!("{user}:{password}"));
        let code = Zeroizing::new(base64::prelude::BASE64_STANDARD.encode(pair.as_bytes()));
        Ok(Self {
            agent,
            root,
            login: Zeroizing::new(format!("Basic {}", *code)),
        })
    }

    /// Find the folder to use from the one the user names: itself if it is empty or has a
    /// vault, or else the one called `inside` in it, which is made if `create`.
    ///
    /// The address of a Nextcloud server is enough: its files are looked for where they are.
    pub fn find(
        address: &str,
        user: &str,
        password: &str,
        inside: &str,
        create: bool,
    ) -> io::Result<Self> {
        let typed = Self::new(address, user, password)?;
        let (chosen, entries) = match typed.entries(&typed.root) {
            Ok(entries) => (typed, entries),
            Err(e) => {
                let elsewhere = !typed.root.path().contains("/remote.php/")
                    && matches!(
                        DavError::of(&e),
                        Some(
                            DavError::NotDav
                                | DavError::Missing
                                | DavError::Moved(_)
                                | DavError::Status(_)
                        )
                    );
                if !elsewhere {
                    return Err(e);
                }
                let files = typed.at(&["remote.php", "dav", "files", user])?;
                match files.entries(&files.root) {
                    Ok(entries) => (files, entries),
                    // A Nextcloud, then.
                    Err(e2) if matches!(DavError::of(&e2), Some(DavError::Login)) => {
                        return Err(e2);
                    }
                    Err(_) => return Err(e),
                }
            }
        };
        if entries.iter().any(|e| e == VAULT_FILE) {
            return Ok(chosen);
        }
        let ours = chosen.at(&[inside])?;
        match ours.entries(&ours.root) {
            Ok(entries) if create || entries.iter().any(|e| e == VAULT_FILE) => return Ok(ours),
            Ok(_) => return Ok(chosen),
            Err(e) if matches!(DavError::of(&e), Some(DavError::Missing)) => {}
            Err(e) => return Err(e),
        }
        // The folder itself is one of the entries.
        if !create || entries.len() <= 1 {
            return Ok(chosen);
        }
        ours.make_folder(&ours.root)?;
        Ok(ours)
    }

    /// The address of the folder.
    pub fn address(&self) -> &str {
        self.root.as_str()
    }

    /// A folder inside of this one.
    fn at(&self, folders: &[&str]) -> io::Result<Self> {
        let mut root = self.root.clone();
        root.path_segments_mut()
            .map_err(|()| DavError::BadAddress)?
            .pop_if_empty()
            .extend(folders)
            .push("");
        Ok(Self {
            agent: self.agent.clone(),
            root,
            login: self.login.clone(),
        })
    }

    fn url(&self, path: &str) -> io::Result<Url> {
        if !is_object_path(path) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "object name"));
        }
        self.root
            .join(path)
            .map_err(|_| DavError::BadAddress.into())
    }

    fn ask(
        &self,
        method: &str,
        url: &Url,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
    ) -> io::Result<Response<Body>> {
        let method = Method::from_bytes(method.as_bytes()).map_err(io::Error::other)?;
        let mut request = Request::builder()
            .method(method)
            .uri(url.as_str())
            .header(header::AUTHORIZATION, self.login.as_str());
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let answer = match body {
            Some(body) => request
                .body(body)
                .map_err(ureq::Error::from)
                .and_then(|r| self.agent.run(r)),
            None => request
                .body(())
                .map_err(ureq::Error::from)
                .and_then(|r| self.agent.run(r)),
        }
        .map_err(|e| failed(&e))?;
        if answer.status().is_redirection() {
            let to = answer
                .headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|to| url.join(to).ok());
            return Err(match to {
                Some(to) => DavError::Moved(to.into()),
                None => DavError::Status(answer.status().as_u16()),
            }
            .into());
        }
        Ok(answer)
    }

    /// Names of the files in a folder, and an empty one for each folder, itself included.
    fn entries(&self, folder: &Url) -> io::Result<Vec<String>> {
        let headers = [
            ("Depth", "1"),
            ("Content-Type", "application/xml; charset=utf-8"),
        ];
        let mut answer = self.ask("PROPFIND", folder, &headers, Some(PROPFIND.as_bytes()))?;
        match answer.status().as_u16() {
            207 => {}
            // A web page.
            200..300 => return Err(DavError::NotDav.into()),
            status => return Err(DavError::of_status(status).into()),
        }
        let text = answer
            .body_mut()
            .with_config()
            .limit(MAX_LIST)
            .read_to_string()
            .map_err(|e| failed(&e))?;
        names(&text).ok_or_else(|| DavError::NotDav.into())
    }

    fn make_folder(&self, folder: &Url) -> io::Result<()> {
        match self.ask("MKCOL", folder, &[], None)?.status().as_u16() {
            // 405: it is already there.
            200..300 | 405 => Ok(()),
            status => Err(DavError::of_status(status).into()),
        }
    }
}

fn failed(e: &ureq::Error) -> io::Error {
    let text = e.to_string();
    if text.contains("invalid peer certificate") {
        DavError::Certificate.into()
    } else {
        DavError::Unreachable(text).into()
    }
}

/// Read a `multistatus` answer. `None` if it is not one.
fn names(text: &str) -> Option<Vec<String>> {
    let xml = roxmltree::Document::parse(text).ok()?;
    let is = |node: &roxmltree::Node<'_, '_>, name: &str| node.has_tag_name(("DAV:", name));
    let root = xml.root_element();
    if !is(&root, "multistatus") {
        return None;
    }
    let mut names = Vec::new();
    for entry in root.children().filter(|n| is(n, "response")) {
        let href = entry
            .children()
            .find(|n| is(n, "href"))
            .and_then(|n| n.text())?
            .trim();
        let folder = href.ends_with('/') || entry.descendants().any(|n| is(&n, "collection"));
        let name = if folder {
            ""
        } else {
            href.rsplit('/').next().unwrap_or_default()
        };
        names.push(name.to_owned());
    }
    Some(names)
}

impl Store for WebDav {
    fn list(&self, folder: &str) -> io::Result<Vec<String>> {
        let mut url = self.url(folder)?;
        url.set_path(&format!("{}/", url.path()));
        let mut names = match self.entries(&url) {
            Ok(names) => names,
            Err(e) if matches!(DavError::of(&e), Some(DavError::Missing)) => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        names.retain(|n| is_object_path(n));
        names.sort_unstable();
        Ok(names)
    }

    fn get(&self, path: &str) -> io::Result<Option<Vec<u8>>> {
        let mut answer = self.ask("GET", &self.url(path)?, &[], None)?;
        match answer.status().as_u16() {
            200 => answer
                .body_mut()
                .with_config()
                .limit(MAX_FILE)
                .read_to_vec()
                .map(Some)
                .map_err(|e| failed(&e)),
            404 => Ok(None),
            status => Err(DavError::of_status(status).into()),
        }
    }

    // Servers show a file once it is complete, and a file cut short does not open. Writing to
    // another name and moving it would add nothing but servers that move badly.
    fn put(&self, path: &str, data: &[u8]) -> io::Result<()> {
        let url = self.url(path)?;
        let headers = [("Content-Type", "application/octet-stream")];
        let put = || -> io::Result<u16> {
            let answer = self.ask("PUT", &url, &headers, Some(data))?;
            Ok(answer.status().as_u16())
        };
        let mut status = put()?;
        // The folder may not be there: 409 by the standard, 404 in Nextcloud, 500 in nginx.
        if matches!(status, 404 | 409 | 500)
            && let Some((folder, _)) = path.split_once('/')
        {
            let mut folder = self.url(folder)?;
            folder.set_path(&format!("{}/", folder.path()));
            self.make_folder(&folder)?;
            status = put()?;
        }
        match status {
            200..300 => Ok(()),
            status => Err(DavError::of_status(status).into()),
        }
    }

    fn delete(&self, path: &str) -> io::Result<()> {
        // Nextcloud would keep these files, which nobody can read, in the user's trash.
        let headers = [("X-NC-Skip-Trashbin", "true")];
        match self
            .ask("DELETE", &self.url(path)?, &headers, None)?
            .status()
            .as_u16()
        {
            200..300 | 404 => Ok(()),
            status => Err(DavError::of_status(status).into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_taken_as_people_type_them() {
        let ok = |a: &str| parse(a).unwrap().to_string();
        assert_eq!(ok(" cloud.example/dav "), "https://cloud.example/dav/");
        assert_eq!(ok("https://a.example/x/?y#z"), "https://a.example/x/");
        assert_eq!(ok("nas.example:8443"), "https://nas.example:8443/");
        for near in [
            "http://192.168.1.5/dav",
            "http://nas/",
            "http://nas.local",
            "http://[fd00::1]/",
            "http://localhost:8080",
        ] {
            assert!(is_unencrypted(near), "{near}");
        }
        for far in [
            "http://cloud.example",
            "http://8.8.8.8",
            "http://nas.local.example",
        ] {
            assert!(matches!(parse(far), Err(DavError::Unencrypted)), "{far}");
        }
        for bad in [
            "",
            "ftp://a.example",
            "https://me:secret@a.example",
            "https://",
        ] {
            assert!(matches!(parse(bad), Err(DavError::BadAddress)), "{bad}");
        }
        assert!(!is_unencrypted("https://nas.local"));
    }

    #[test]
    fn lists_of_different_servers_are_understood() {
        let nextcloud = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:s="http://sabredav.org/ns">
<d:response><d:href>/remote.php/dav/files/me/changes/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>
<d:response><d:href>/remote.php/dav/files/me/changes/ab-1.x</d:href><d:propstat><d:prop><d:resourcetype/></d:prop></d:propstat></d:response>
</d:multistatus>"#;
        assert_eq!(names(nextcloud).unwrap(), ["", "ab-1.x"]);
        let other = r#"<D:multistatus xmlns:D="DAV:"><D:response>
<D:href>https://a.example/changes/f1</D:href></D:response>
<D:response><D:href>/changes/sub</D:href><D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop></D:propstat></D:response></D:multistatus>"#;
        assert_eq!(names(other).unwrap(), ["f1", ""]);
        assert!(names("<html></html>").is_none() && names("no").is_none());
        // Entities could make a small answer huge.
        let bomb = r#"<!DOCTYPE a [<!ENTITY b "c">]><multistatus xmlns="DAV:">&b;</multistatus>"#;
        assert!(names(bomb).is_none());
    }

    #[test]
    fn the_password_is_not_shown() {
        let store = WebDav::new("https://a.example", "me", "secret").unwrap();
        assert_eq!(format!("{store:?}"), "WebDav { .. }");
    }
}
