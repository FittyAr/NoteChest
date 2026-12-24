//! What a device does to sync, without its screens: the places it uses, the network of the
//! user's devices, the steps of the setup and the rounds.
//!
//! The desktop and mobile apps share it, and add when to do each thing and what to draw.
//! Everything here blocks: call it from the background.

mod net;
mod phrase;
mod places;
mod round;
mod setup;
mod text;

pub use net::{
    CODE_LASTS, Contact, Entered, Hooks, Invitation, Net, News, PeerRound, device_name,
    parse_address,
};
pub use phrase::{CHECKED, WORDS, matches, words_to_check};
pub use places::{Places, SyncDav, SyncFolder, SyncInternet, SyncLan, Where};
pub use round::{DavTrouble, Outcome, Ready, Round};
pub use setup::{
    Found, Keys, Phase, Setup, change, conflicts_of, continue_restored, create, create_for_lan,
    forget_dav, join, keep_key, leave, link, look, relay, unlock, use_internet, use_lan,
};
pub use text::{contact_text, describe, internet_state, leave_text};

use std::time::Duration;

/// How often the folder and the server are looked at.
pub const EVERY: Duration = Duration::from_secs(60);
/// Time between two rounds while there are changes to send. Each one writes a file.
pub const AFTER_CHANGES: Duration = Duration::from_secs(15);
