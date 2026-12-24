use thiserror::Error;

/// Errors of the sync engine.
#[derive(Debug, Error)]
pub enum SyncError {
    /// The local database failed.
    #[error(transparent)]
    Db(#[from] notechest_db::DbError),
    /// A key or an encrypted object is not usable.
    #[error(transparent)]
    Crypto(#[from] notechest_crypto::CryptoError),
    /// The store could not be read or written.
    #[error("sync store: {0}")]
    Io(#[from] std::io::Error),
    /// The engine's own data does not parse.
    #[error("sync data: {0}")]
    Json(#[from] serde_json::Error),
    /// This collection does not use sync.
    #[error("sync is not set up")]
    NotSetUp,
    /// This collection already belongs to a vault.
    #[error("sync is already set up")]
    AlreadySetUp,
    /// There is no vault in the store. Perhaps its folder or drive is not available.
    #[error("there is no vault in the store")]
    NoVault,
    /// The store already has a vault, so a new one cannot be created there.
    #[error("the store already has a vault")]
    VaultExists,
    /// The store has a vault, but not the one of this collection.
    #[error("the store belongs to another vault")]
    OtherVault,
    /// The recovery phrase does not open the vault.
    #[error("the recovery phrase does not match the vault")]
    WrongPhrase,
    /// Joining needs a collection without cards or tags.
    #[error("the collection already has cards or tags")]
    NotEmpty,
    /// Another device writes in a format this version cannot read.
    #[error("the vault needs a newer version of NoteChest")]
    NewerFormat,
    /// The version of the card to use is no longer there.
    #[error("that version of the card no longer exists")]
    NoSuchVersion,
    /// The other device is not one of the vault's.
    #[error("that device is not linked")]
    NotLinked,
    /// The user of the other device did not let this one in.
    #[error("the other device refused")]
    Denied,
    /// The devices are already talking to each other.
    #[error("the other device is busy")]
    Busy,
    /// The versions are encrypted and must be unlocked to be separated.
    #[error("the card must be unlocked first")]
    Locked,
}

/// Result type of the sync engine.
pub type SyncResult<T> = Result<T, SyncError>;
