//! Sync between a user's devices without a server of our own.
//!
//! Devices leave encrypted files for each other in a [`Store`] that needs no trust: a folder
//! today, and any other place that can hold files. Or they talk to each other directly, through
//! a [`Link`]. The design is in `docs/PLAN.md` §11.
//!
//! - [`clock`] and [`state`]: what is exchanged and how it merges. Pure data.
//! - `vault`: the files, sealed with a key only the user's devices have.
//! - `session`: from the collection to the states and back, inside one transaction.
//! - `peers` and `linking`: devices that talk to each other, and how one more is let in.
//! - [`Engine`]: setting up a vault, one sync round, and conflicts.
//!
//! This crate knows nothing about the UI, and never blocks on anything but the store and the
//! database: callers run it on a background thread. The vault key is handed to the caller,
//! which keeps it in the system's credential store.

pub mod clock;
mod editing;
mod engine;
mod error;
mod linking;
mod peers;
mod restoring;
mod session;
pub mod state;
mod store;
mod vault;

pub use editing::Seen;
pub use engine::{Conflict, Engine, Info, OtherVersion, Report, Resolution};
pub use error::{SyncError, SyncResult};
pub use linking::{LinkAnswer, LinkRequest};
pub use notechest_crypto::{LinkCode, LinkKey, RecoveryPhrase, VaultKey};
pub use peers::{Answer, Link, Peer, Reach, Welcome};
pub use store::{FolderStore, Store, is_object_path};
