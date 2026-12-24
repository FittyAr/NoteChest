//! Letting one more device in, with a code shown on one and typed on the other.
//!
//! The new device sends a [`LinkRequest`] and gets a [`LinkAnswer`], both sealed with the
//! code. A request that opens proves that its sender knows the code; the user still confirms
//! the name before the vault key is handed over.

use notechest_crypto::LinkKey;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::error::{SyncError, SyncResult};
use crate::peers::Welcome;

/// Sent by the device that wants in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkRequest {
    /// Its name, to show it.
    pub name: String,
    /// The vault it already belongs to: devices that share a store may link as well.
    pub vault: Option<Uuid>,
}

/// The answer of the device that shows the code.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "snake_case")]
pub enum LinkAnswer {
    /// It is in.
    Welcome(Welcome),
    /// The user said no.
    Denied,
    /// It belongs to another vault.
    OtherVault,
}

macro_rules! sealed {
    ($t:ty) => {
        impl $t {
            /// Seal it for the device `to`.
            pub fn seal(&self, key: &LinkKey, from: &str, to: &str) -> SyncResult<Vec<u8>> {
                let json = Zeroizing::new(serde_json::to_vec(self)?);
                Ok(key.seal(from, to, &json)?)
            }

            /// Open one sent by `from`. Fails if it was not sealed with the same code.
            pub fn open(key: &LinkKey, from: &str, to: &str, sealed: &[u8]) -> SyncResult<Self> {
                Ok(serde_json::from_slice(&key.open(from, to, sealed)?)?)
            }
        }
    };
}
sealed!(LinkRequest);
sealed!(LinkAnswer);

impl LinkAnswer {
    /// The vault, if the device was let in.
    pub fn accepted(self) -> SyncResult<Welcome> {
        match self {
            Self::Welcome(welcome) => Ok(welcome),
            Self::Denied => Err(SyncError::Denied),
            Self::OtherVault => Err(SyncError::OtherVault),
        }
    }
}
