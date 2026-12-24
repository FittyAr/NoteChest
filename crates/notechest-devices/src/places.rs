//! The places where a device syncs, as its preferences keep them.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD as B64;
use notechest_sync::{Engine, FolderStore, Store, SyncResult};
use notechest_transport::{VpnPlace, WebDav};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

/// Folder made inside the chosen one if that has other things.
pub(crate) const SUBFOLDER: &str = "NoteChest sync";

/// Where this computer syncs. The rest (vault, identity) is in the database, and the key in
/// the credential store.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncFolder {
    /// Name of the store for the engine.
    pub store: String,
    /// Where it is.
    pub path: PathBuf,
}

/// A folder in a WebDAV server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncDav {
    /// Name of the store for the engine.
    pub store: String,
    /// Its address.
    pub address: String,
    /// The name to sign in with.
    pub user: String,
    /// The password (base64), sealed with the vault key.
    pub password: String,
}

/// This computer among the user's devices in the local network.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncLan {
    /// Secret of its identity (base64), sealed with the vault key.
    pub identity: String,
    /// Where it listens.
    pub port: u16,
    /// Where the other devices were the last time.
    #[serde(default)]
    pub known: BTreeMap<String, SocketAddr>,
    /// Where they are inside of a VPN such as Tailscale.
    #[serde(default)]
    pub vpn: BTreeMap<String, VpnPlace>,
    /// Also find each other through the internet.
    #[serde(default)]
    pub internet: Option<SyncInternet>,
}

/// How to find the user's devices outside of the local network.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncInternet {
    /// Address of the user's relay.
    pub relay: Option<String>,
    /// What it asks for to be used (base64), sealed with the vault key.
    #[serde(default)]
    pub token: Option<String>,
}

/// Where this computer syncs.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Places {
    /// A folder.
    pub folder: Option<SyncFolder>,
    /// A server.
    pub dav: Option<SyncDav>,
    /// The other devices.
    pub lan: Option<SyncLan>,
}

impl Places {
    /// Whether there is nowhere to sync.
    pub fn none(&self) -> bool {
        self.folder.is_none() && self.dav.is_none() && self.lan.is_none()
    }
}

/// The folder to use when the user chose `chosen`: the one inside made by us, if there is
/// one or `chosen` has other things.
pub(crate) fn place(chosen: &Path, create: bool) -> std::io::Result<PathBuf> {
    let inside = chosen.join(SUBFOLDER);
    if chosen.join("vault.json").exists() {
        return Ok(chosen.to_owned());
    }
    if inside.join("vault.json").exists() || !create {
        return Ok(if inside.is_dir() {
            inside
        } else {
            chosen.to_owned()
        });
    }
    let has_things = std::fs::read_dir(chosen)?.next().is_some();
    if !has_things {
        return Ok(chosen.to_owned());
    }
    std::fs::create_dir_all(&inside)?;
    Ok(inside)
}

pub(crate) fn new_folder(path: PathBuf) -> SyncFolder {
    SyncFolder {
        store: format!("folder-{}", uuid::Uuid::now_v7().simple()),
        path,
    }
}

pub(crate) fn open_dav(engine: &Engine, dav: &SyncDav) -> SyncResult<WebDav> {
    let sealed = B64
        .decode(&dav.password)
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    let password = engine.open_password(&sealed)?;
    Ok(WebDav::new(&dav.address, &dav.user, &password)?)
}

/// A place the user chose, with what is needed to enter it.
pub enum Where {
    /// A folder of this device.
    Folder(PathBuf),
    /// A server.
    Dav {
        /// Its address.
        address: String,
        /// The name to sign in with.
        user: String,
        /// Its password.
        password: Zeroizing<String>,
    },
}

/// The same place once found.
pub(crate) struct Spot {
    pub(crate) store: Box<dyn Store>,
    /// Name of the store for the engine.
    pub(crate) id: String,
    pub(crate) found: Where,
}

impl Where {
    /// Find the folder to use (see [`place`]).
    pub(crate) fn find(self, create: bool) -> SyncResult<Spot> {
        match self {
            Self::Folder(path) => {
                let folder = new_folder(place(&path, create)?);
                Ok(Spot {
                    store: Box::new(FolderStore::new(&folder.path)),
                    id: folder.store,
                    found: Self::Folder(folder.path),
                })
            }
            Self::Dav {
                address,
                user,
                password,
            } => {
                let store = WebDav::find(&address, &user, &password, SUBFOLDER, create)?;
                Ok(Spot {
                    id: format!("dav-{}", uuid::Uuid::now_v7().simple()),
                    found: Self::Dav {
                        address: store.address().to_owned(),
                        user,
                        password,
                    },
                    store: Box::new(store),
                })
            }
        }
    }
}

impl Spot {
    /// Add it to the places of this computer.
    pub(crate) fn keep(self, engine: &Engine, places: &mut Places) -> SyncResult<()> {
        let store = self.id;
        match self.found {
            Where::Folder(path) => places.folder = Some(SyncFolder { store, path }),
            Where::Dav {
                address,
                user,
                password,
            } => {
                places.dav = Some(SyncDav {
                    store,
                    address,
                    user,
                    password: B64.encode(engine.seal_password(&password)?),
                });
            }
        }
        Ok(())
    }
}
