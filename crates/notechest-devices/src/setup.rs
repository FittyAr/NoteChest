//! Looking at how sync is set up, and the steps that change it.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use notechest_core::{CardId, UserId};
use notechest_db::Database;
use notechest_i18n::t;
use notechest_sync::{Engine, OtherVersion, RecoveryPhrase, SyncError, SyncResult, VaultKey};
use notechest_transport::{Config, DEFAULT_PORT, Internet, Lan};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::net::{self, Entered, Net};
use crate::places::{Places, SyncLan, Where};
use crate::text::{say, told};

/// Where the system keeps the keys of the vaults.
pub trait Keys: Send + Sync {
    /// The key of a vault.
    fn read(&self, vault: Uuid) -> Option<Zeroizing<String>>;
    /// Keep a key, or with `None` forget it. Returns whether it was done.
    fn write(&self, vault: Uuid, key: Option<&str>) -> bool;
}

/// How sync stands on this device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// Not looked at yet.
    #[default]
    Unknown,
    /// Sync is not in use.
    Off,
    /// Another user of this database syncs their cards.
    OtherUser,
    /// The key is not in this computer: it needs the recovery phrase.
    NoKey,
    /// This computer knows neither a folder nor other devices (e.g. a portable copy).
    NoPlace,
    /// A backup was restored: the user has to say which cards count.
    Restored,
    /// Rounds run by themselves.
    On,
}

/// What [`look`] found out.
pub struct Found {
    /// How sync stands.
    pub phase: Phase,
    /// The vault, if it can be opened.
    pub engine: Option<Engine>,
    /// Who syncs.
    pub user: Option<UserId>,
    /// Where.
    pub places: Places,
    /// The system does not keep the key: it is lost on quitting.
    pub key_not_kept: bool,
    /// The cards with several versions.
    pub conflicts: HashMap<CardId, Vec<OtherVersion>>,
}

/// The cards with several versions to choose from.
pub fn conflicts_of(engine: &Engine) -> SyncResult<HashMap<CardId, Vec<OtherVersion>>> {
    Ok(engine
        .conflicts()?
        .into_iter()
        .filter_map(|c| Some((c.card.parse().ok()?, c.others)))
        .collect())
}

/// Look at how sync is set up (blocking).
pub fn look(
    db: &Database,
    keys: &dyn Keys,
    me: UserId,
    engine: Option<Engine>,
    places: Places,
    restored: bool,
) -> SyncResult<Found> {
    let mut found = Found {
        phase: Phase::Off,
        engine: None,
        user: None,
        places,
        key_not_kept: false,
        conflicts: HashMap::new(),
    };
    let Some(info) = Engine::info(db)? else {
        return Ok(found);
    };
    found.user = Some(info.user);
    if info.user != me {
        found.phase = Phase::OtherUser;
        return Ok(found);
    }
    let kept = keys.read(info.vault);
    found.key_not_kept = kept.is_none();
    let engine = match (engine, kept) {
        (Some(engine), _) => Some(engine),
        (None, Some(key)) => match VaultKey::from_base64(&key) {
            Ok(key) => Some(Engine::open(db, key)?),
            Err(_) => None,
        },
        (None, None) => None,
    };
    let Some(engine) = engine else {
        found.phase = Phase::NoKey;
        return Ok(found);
    };
    found.conflicts = conflicts_of(&engine)?;
    found.engine = Some(engine);
    found.phase = if found.places.none() {
        Phase::NoPlace
    } else if restored {
        Phase::Restored
    } else {
        Phase::On
    };
    Ok(found)
}

/// Keep the key of the vault for the next start.
pub fn keep_key(db: &Database, keys: &dyn Keys, engine: &Engine) -> SyncResult<()> {
    if let Some(info) = Engine::info(db)?
        && !keys.write(info.vault, Some(&engine.key().to_base64()))
    {
        tracing::warn!("the sync key is not kept");
    }
    Ok(())
}

/// What a step of the setup leaves.
pub type Setup = (Option<Engine>, Places);

/// Start a vault with the cards of this device.
pub fn create(db: &Database, me: UserId, at: Where, phrase: &RecoveryPhrase) -> SyncResult<Setup> {
    let spot = at.find(true)?;
    let engine = Engine::create(db, me, &spot.id, &*spot.store, phrase)?;
    let mut places = Places::default();
    spot.keep(&engine, &mut places)?;
    Ok((Some(engine), places))
}

/// The same, for the devices of the local network.
pub fn create_for_lan(db: &Database, me: UserId, phrase: &RecoveryPhrase) -> SyncResult<Setup> {
    let engine = Engine::start(db, me, phrase)?;
    let places = Places {
        lan: Some(net::new_identity(&engine)?),
        ..Default::default()
    };
    Ok((Some(engine), places))
}

/// Bring the cards of a vault to this device. `welcome` are cards the app made, which do not
/// make a collection used.
pub fn join(
    db: &Database,
    me: UserId,
    at: Where,
    phrase: &RecoveryPhrase,
    welcome: &[CardId],
) -> SyncResult<Setup> {
    let spot = at.find(false)?;
    let engine = Engine::join(db, me, &spot.id, &*spot.store, phrase, welcome)?;
    let mut places = Places::default();
    spot.keep(&engine, &mut places)?;
    Ok((Some(engine), places))
}

/// Give this device the key again.
pub fn unlock(db: &Database, phrase: &RecoveryPhrase, places: Places) -> SyncResult<Setup> {
    Ok((Some(Engine::unlock(db, phrase)?), places))
}

/// Link this device with the one that shows a code. If this one has no vault, it joins.
/// `name` is what the other one calls this device.
pub fn link(
    db: &Database,
    me: UserId,
    (engine, net, mut places): (Option<Engine>, Option<Arc<Net>>, Places),
    entered: &Entered,
    name: &str,
    welcome: &[CardId],
) -> SyncResult<Setup> {
    let vault = Engine::info(db)?.map(|i| i.vault);
    if vault.is_none() && !Engine::can_join(db, me, welcome)? {
        return Err(SyncError::NotEmpty);
    }
    let internet = entered.internet();
    if let (Some(engine), Some(net)) = (&engine, &net) {
        if internet.is_some() && !net.is_far() {
            return Err(say(t("sync.internet.error.turn_on_first")));
        }
        engine.meet(&net.ask(entered, name, vault)?.accepted()?)?;
        if let Some(lan) = &mut places.lan {
            lan.known = net.known();
            lan.vpn = net.vpn();
        }
        return Ok((Some(engine.clone()), places));
    }
    let secret = Lan::new_secret();
    let config = Config {
        secret: secret.clone(),
        port: DEFAULT_PORT,
        known: BTreeMap::new(),
        vpn: BTreeMap::new(),
        discovery: true,
        internet: internet.clone(),
    };
    let lan = Lan::start(config, Arc::new(net::Nobody)).map_err(|e| told(&e))?;
    let answer = net::ask(&lan, entered, name, vault)?.accepted()?;
    let engine = match engine {
        Some(engine) => {
            engine.meet(&answer)?;
            engine
        }
        None => Engine::join_peer(db, me, &answer, welcome)?,
    };
    places.lan = Some(SyncLan {
        identity: net::sealed(&engine, &secret)?,
        port: lan.port(),
        known: lan.known(),
        vpn: lan.vpn(),
        internet: internet
            .map(|i| net::seal_internet(&engine, &i))
            .transpose()?,
    });
    Ok((Some(engine), places))
}

/// Use a folder or a server, instead of the one of its kind in use if there is one. It may be
/// the same one in another place, or with a new password.
pub fn change(engine: Engine, mut places: Places, at: Where) -> SyncResult<Setup> {
    let old = match &at {
        Where::Folder(_) => places.folder.as_ref().map(|f| f.store.clone()),
        Where::Dav { .. } => places.dav.as_ref().map(|d| d.store.clone()),
    };
    let mut spot = at.find(true)?;
    match old {
        Some(old) => spot.id = engine.move_store(&old, &spot.id, &*spot.store)?,
        None => engine.add_store(&spot.id, &*spot.store)?,
    }
    spot.keep(&engine, &mut places)?;
    Ok((Some(engine), places))
}

/// Stop using the server. What is in it stays there.
pub fn forget_dav(engine: Engine, mut places: Places) -> SyncResult<Setup> {
    if let Some(dav) = places.dav.take() {
        engine.remove_store(&dav.store)?;
    }
    Ok((Some(engine), places))
}

/// Take part in the local network, or stop doing it.
pub fn use_lan(engine: Engine, mut places: Places, on: bool) -> SyncResult<Setup> {
    places.lan = if on {
        Some(net::new_identity(&engine)?)
    } else {
        // The others would go on calling.
        engine.set_reach(None, Vec::new())?;
        None
    };
    Ok((Some(engine), places))
}

/// Also look for the devices through the internet, or stop doing it. Without a new key, the
/// same relay goes on with the one it had.
pub fn use_internet(
    engine: Engine,
    mut places: Places,
    internet: Option<Internet>,
) -> SyncResult<Setup> {
    if let Some(lan) = &mut places.lan {
        let old = lan.internet.take();
        lan.internet = match internet {
            None => None,
            Some(internet) => {
                let mut new = net::seal_internet(&engine, &internet)?;
                if let Some(old) = old
                    && new.token.is_none()
                    && old.relay == new.relay
                {
                    new.token = old.token;
                }
                Some(new)
            }
        };
    }
    Ok((Some(engine), places))
}

/// The relay of this device or, without one, that of another device: usually all use the same.
pub fn relay(engine: &Engine, places: &Places) -> Option<String> {
    let mine = places.lan.as_ref()?.internet.as_ref();
    mine.and_then(|i| i.relay.clone()).or_else(|| {
        let peers = engine.peers().ok()?;
        peers
            .iter()
            .find_map(|p| engine.reach_of(&p.id).ok()??.relay)
    })
}

/// Stop syncing here. Cards stay, here and in the other places.
pub fn leave(db: &Database, keys: &dyn Keys, engine: Option<Engine>) -> SyncResult<Setup> {
    if let Some(info) = Engine::info(db)? {
        match engine {
            Some(engine) => engine.leave()?,
            // Without the key there is no engine, only its records.
            None => Engine::forget(db)?,
        }
        if !keys.write(info.vault, None) {
            tracing::warn!("the sync key was not removed");
        }
    }
    Ok((None, Places::default()))
}

/// Go on after restoring a backup: with what the other devices have, or with the backup.
pub fn continue_restored(engine: Engine, places: Places, use_backup: bool) -> SyncResult<Setup> {
    // Other devices know changes made here after the backup: they are not to be confused
    // with the ones made from now on.
    engine.is_a_copy()?;
    if use_backup {
        engine.make_current()?;
    }
    Ok((Some(engine), places))
}

#[cfg(test)]
mod tests {
    use notechest_sync::FolderStore;

    use super::*;
    use crate::places::{SUBFOLDER, Spot, new_folder, open_dav, place};

    struct NoKeys;
    impl Keys for NoKeys {
        fn read(&self, _: Uuid) -> Option<Zeroizing<String>> {
            None
        }
        fn write(&self, _: Uuid, _: Option<&str>) -> bool {
            false
        }
    }

    #[test]
    fn the_folder_does_not_get_mixed_with_other_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        // Empty: used as it is.
        assert_eq!(place(root, true).unwrap(), root);
        // With other things: one of our own inside.
        std::fs::write(root.join("photo.jpg"), b"x").unwrap();
        let ours = root.join(SUBFOLDER);
        assert_eq!(place(root, false).unwrap(), root);
        assert_eq!(place(root, true).unwrap(), ours);
        std::fs::write(ours.join("vault.json"), b"{}").unwrap();
        // The other device may choose either.
        assert_eq!(place(root, false).unwrap(), ours);
        assert_eq!(place(root, true).unwrap(), ours);
        assert_eq!(place(&ours, false).unwrap(), ours);
        assert!(place(&root.join("missing"), true).is_err());
    }

    #[test]
    fn the_password_of_a_server_is_kept_sealed() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open_in_memory().unwrap();
        let me = db.create_user("me", "Me", None, true).unwrap().id;
        let phrase = RecoveryPhrase::generate().unwrap();
        let store = FolderStore::new(dir.path());
        let engine = Engine::create(&db, me, "s", &store, &phrase).unwrap();
        let spot = Spot {
            store: Box::new(store),
            id: "dav-1".into(),
            found: Where::Dav {
                address: "https://cloud.example/".into(),
                user: "ana".into(),
                password: Zeroizing::new("contraseña".into()),
            },
        };
        let mut places = Places::default();
        assert!(places.none());
        spot.keep(&engine, &mut places).unwrap();
        let dav = places.dav.clone().unwrap();
        let kept = serde_json::to_string(&dav).unwrap();
        assert!(!kept.contains("contrase") && !places.none());
        let sealed =
            base64::Engine::decode(&base64::prelude::BASE64_STANDARD, &dav.password).unwrap();
        assert_eq!(*engine.open_password(&sealed).unwrap(), "contraseña");
        assert_eq!(open_dav(&engine, &dav).unwrap().address(), dav.address);
        // Another vault cannot use it.
        let other = Database::open_in_memory().unwrap();
        let me = other.create_user("me", "Me", None, true).unwrap().id;
        let other = Engine::start(&other, me, &phrase).unwrap();
        assert!(open_dav(&other, &dav).is_err());
    }

    #[test]
    fn looking_finds_what_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let store = FolderStore::new(dir.path());
        let db = Database::open_in_memory().unwrap();
        let me = db.create_user("me", "Me", None, true).unwrap().id;
        let other = db.create_user("other", "Other", None, false).unwrap().id;
        let phase = |engine, folder, restored, who| {
            let places = Places {
                folder,
                ..Default::default()
            };
            look(&db, &NoKeys, who, engine, places, restored)
                .unwrap()
                .phase
        };
        assert_eq!(phase(None, None, false, me), Phase::Off);
        let phrase = RecoveryPhrase::generate().unwrap();
        let engine = Engine::create(&db, me, "s", &store, &phrase).unwrap();
        let folder = Some(new_folder(dir.path().to_owned()));
        assert_eq!(phase(None, folder.clone(), false, me), Phase::NoKey);
        let engine = Some(engine);
        assert_eq!(phase(engine.clone(), None, false, me), Phase::NoPlace);
        assert_eq!(
            phase(engine.clone(), folder.clone(), true, me),
            Phase::Restored
        );
        assert_eq!(phase(engine.clone(), folder.clone(), false, me), Phase::On);
        assert_eq!(phase(engine, folder, false, other), Phase::OtherUser);
    }
}
