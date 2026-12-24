//! Errors in the user's words.

use notechest_i18n::{relative_time, t, t_args};
use notechest_sync::SyncError;
use notechest_transport::{DavError, RelayState, TransportError};

use crate::net::{Contact, Net};

/// Text for the user.
pub fn describe(e: &SyncError) -> String {
    if let SyncError::Io(io) = e
        && let Some(told) = io.get_ref().and_then(|e| e.downcast_ref::<Told>())
    {
        return told.to_string();
    }
    if let SyncError::Io(io) = e
        && let Some(e) = DavError::of(io)
    {
        return describe_dav(e);
    }
    match e {
        SyncError::Io(io) if io.kind() == std::io::ErrorKind::NotFound => t("sync.error.no_folder"),
        SyncError::NoVault => t("sync.error.no_vault"),
        SyncError::VaultExists => t("sync.error.vault_exists"),
        SyncError::OtherVault => t("sync.error.other_vault"),
        SyncError::WrongPhrase | SyncError::Crypto(_) => t("sync.error.wrong_phrase"),
        SyncError::NotEmpty => t("sync.error.not_empty"),
        SyncError::NewerFormat => t("sync.error.newer_format"),
        SyncError::NoSuchVersion => t("sync.error.no_such_version"),
        SyncError::Locked => t("sync.error.locked"),
        SyncError::Denied => t("sync.lan.error.denied"),
        other => t_args("sync.error.other", &[("error", &other.to_string())]),
    }
}

/// What stopping means, with `conflicts` cards waiting for the user to choose a version.
pub fn leave_text(conflicts: usize) -> String {
    let mut text = t("sync.leave_confirm");
    if conflicts > 0 {
        text.push(' ');
        text.push_str(&t_args(
            "sync.leave_conflicts",
            &[("n", &conflicts.to_string())],
        ));
    }
    text
}

fn describe_dav(e: &DavError) -> String {
    match e {
        DavError::BadAddress => t("sync.dav.error.bad_address"),
        DavError::Unencrypted => t("sync.dav.error.unencrypted"),
        DavError::Login => t("sync.dav.error.login"),
        DavError::Forbidden => t("sync.dav.error.forbidden"),
        DavError::Missing => t("sync.dav.error.missing"),
        DavError::NotDav => t("sync.dav.error.not_dav"),
        DavError::Moved(to) => t_args("sync.dav.error.moved", &[("address", to)]),
        DavError::Full => t("sync.dav.error.full"),
        DavError::TooLarge => t("sync.dav.error.too_large"),
        DavError::Certificate => t("sync.dav.error.certificate"),
        DavError::Unreachable(_) => t("sync.dav.error.unreachable"),
        DavError::Status(status) => {
            t_args("sync.dav.error.status", &[("status", &status.to_string())])
        }
    }
}

/// Text for the user.
pub(crate) fn describe_network(e: &TransportError) -> String {
    match e {
        TransportError::NotFound => t("sync.lan.error.not_found"),
        TransportError::NotAccepted => t("sync.lan.error.not_accepted"),
        TransportError::NotLocal => t("sync.lan.error.not_local"),
        TransportError::BadRelay => t("sync.internet.error.bad_relay"),
        other => t_args("sync.error.other", &[("error", &other.to_string())]),
    }
}

/// An error already in the user's words.
#[derive(Debug)]
pub(crate) struct Told(pub String);

impl std::fmt::Display for Told {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Told {}

pub(crate) fn say(text: String) -> SyncError {
    SyncError::Io(std::io::Error::other(Told(text)))
}

pub(crate) fn told(e: &TransportError) -> SyncError {
    say(describe_network(e))
}

/// How it goes with a device.
pub fn contact_text(contact: &Contact) -> String {
    match contact {
        Contact { refused: true, .. } => t("sync.lan.refused"),
        Contact {
            synced: Some(at), ..
        } => t_args("sync.last", &[("time", &relative_time(*at))]),
        Contact { away: true, .. } => t("sync.lan.away"),
        _ => t("sync.never"),
    }
}

/// How this device finds the ones in other networks.
pub fn internet_state(net: &Net) -> String {
    match net.relay() {
        _ if !net.is_far() => t("sync.internet.intro"),
        Some((relay, state)) => {
            let key = match state {
                RelayState::Connected => "sync.internet.relay_on",
                RelayState::Away => "sync.internet.relay_away",
                RelayState::Refused => "sync.internet.relay_refused",
            };
            t_args(key, &[("relay", &relay)])
        }
        None if net.is_public() => t("sync.internet.direct"),
        None => t("sync.internet.direct_hidden"),
    }
}
