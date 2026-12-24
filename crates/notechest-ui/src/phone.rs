//! Phones that had the first mobile app, whose screens were its own: its collection is the
//! same, but it kept what surrounds it in another way.

use std::path::Path;

use notechest_db::Database;
use notechest_devices::Places;

use crate::local_config::LocalConfig;

/// Where that app kept the places it synced with.
const PLACES_FILE: &str = "sync.json";

/// Take over what the first mobile app left in `root`, if it was here. Blocks.
pub(crate) fn adopt(root: &Path) {
    let file = root.join(PLACES_FILE);
    if notechest_db::has_collection(root)
        && let Err(e) = adopt_account(root)
    {
        tracing::error!("adopt the account of the phone: {e:?}");
    }
    let Ok(json) = std::fs::read(&file) else {
        return;
    };
    match serde_json::from_slice::<Places>(&json) {
        Ok(places) => {
            let mut config = LocalConfig::load(root);
            if config.sync_dav.is_none() && config.sync_lan.is_none() && config.sync.is_none() {
                config.sync = places.folder;
                config.sync_dav = places.dav;
                config.sync_lan = places.lan;
            }
            if let Err(e) = config.save(root) {
                // Tried again the next time.
                tracing::error!("adopt the sync setup: {}", e.kind());
                return;
            }
        }
        Err(_) => tracing::warn!("the sync setup of the phone cannot be read"),
    }
    if let Err(e) = std::fs::rename(&file, root.join("sync.json.adopted")) {
        tracing::warn!("set the old sync setup aside: {}", e.kind());
    }
}

/// It made its only account without asking anything: nothing says that the collection was set
/// up, and its language was always the one of the system.
fn adopt_account(root: &Path) -> notechest_db::DbResult<()> {
    let db = Database::open(
        &root.join(notechest_db::DATABASE_FILE),
        Some(&root.join("backups")),
    )?;
    let mut app = db.app_settings()?;
    let users = db.list_users()?;
    let ([user], false) = (users.as_slice(), app.initialized) else {
        return Ok(());
    };
    let mut settings = db.user_settings(user.id)?;
    settings.language = notechest_i18n::SYSTEM_LANGUAGE.into();
    db.save_user_settings(user.id, &settings)?;
    app.initialized = true;
    db.save_app_settings(&app)
}

#[cfg(test)]
mod tests {
    use notechest_core::{Actor, AuthMode, NewCard};

    use super::*;

    const SYNC: &str = r#"{"folder":null,
        "dav":{"store":"s","address":"https://cloud.example/","user":"ana","password":"sealed"},
        "lan":{"identity":"sealed","port":4711}}"#;

    #[test]
    fn what_the_first_mobile_app_left_is_taken_over() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let db = Database::open(&root.join(notechest_db::DATABASE_FILE), None).unwrap();
        let me = db.create_user("me", "me", None, true).unwrap();
        let card = db
            .create_card(&Actor::user(me.id), NewCard::default())
            .unwrap();
        drop(db);
        std::fs::write(root.join(PLACES_FILE), SYNC).unwrap();

        adopt(root);
        let db = Database::open(&root.join(notechest_db::DATABASE_FILE), None).unwrap();
        let app = db.app_settings().unwrap();
        assert!(app.initialized);
        assert_eq!(app.auth_mode, AuthMode::NoPassword);
        assert_eq!(db.card(card.id).unwrap().id, card.id);
        let config = LocalConfig::load(root);
        assert_eq!(config.sync_dav.unwrap().user, "ana");
        assert_eq!(config.sync_lan.unwrap().port, 4711);
        assert!(!root.join(PLACES_FILE).exists());

        // Once: what is set up later stays.
        let mut config = LocalConfig::load(root);
        config.sync_lan = None;
        config.save(root).unwrap();
        adopt(root);
        assert!(LocalConfig::load(root).sync_lan.is_none());
    }

    #[test]
    fn a_new_phone_has_nothing_to_take_over() {
        let dir = tempfile::tempdir().unwrap();
        adopt(dir.path());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
