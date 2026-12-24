//! What a vault looks like in a store.
//!
//! ```text
//! vault.json            which vault this is (not encrypted; says nothing about the user)
//! recovery              the vault key, sealed with the recovery phrase
//! changes/<device>-<sequence>-<random>
//! blobs/<name>          one attachment each
//! ```
//!
//! Every device writes and deletes only its own files in `changes`, so no two devices ever
//! write the same file. `<device>` and blob names are keyed hashes.
//!
//! Sealed files start with a header in clear: `NCSV`, the format that wrote it and the oldest
//! format able to read it. The header is authenticated together with the path.

use notechest_core::UserId;
use notechest_crypto::{RecoveryPhrase, VaultKey};
use notechest_db::SyncBlob;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::clock::DeviceId;
use crate::state::{CardState, TagState, UserState};
use crate::{Store, SyncError, SyncResult};

/// Format of the files written by this version.
pub(crate) const FORMAT: u16 = 2;
/// Oldest format that can read them.
const MIN_READER: u16 = 2;
const MAGIC: &[u8; 4] = b"NCSV";
const HEADER_LEN: usize = 8;

const VAULT_FILE: &str = "vault.json";
const RECOVERY_FILE: &str = "recovery";
pub(crate) const CHANGES: &str = "changes";
pub(crate) const BLOBS: &str = "blobs";

/// `vault.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Descriptor {
    app: String,
    format: u16,
    vault: Uuid,
}

/// What the recovery phrase opens.
#[derive(Serialize, Deserialize)]
struct Recovery {
    key: Zeroizing<String>,
    user: String,
}

/// One entity and its state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Entity {
    User { id: String, state: UserState },
    Tag { id: String, state: TagState },
    Card { id: String, state: CardState },
}

/// A recent object of the same device, to find where two copies of a database parted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Mark {
    /// Object name.
    pub name: String,
    /// The device's change counter when it was written.
    pub n: u64,
}

/// Content of a file in `changes`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Batch {
    /// Sequence numbers of the device's objects that still matter, this one included, so a
    /// reader notices missing ones.
    pub live: Vec<i64>,
    /// Its latest objects.
    pub marks: Vec<Mark>,
    /// Names the device had before (see `Session::renew_identity`): nobody looks after
    /// their files any more.
    #[serde(default)]
    pub retired: Vec<String>,
    /// The entities.
    pub entities: Vec<Entity>,
}

/// `<device>-<sequence>-<random>`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ObjectName {
    pub device: String,
    pub seq: i64,
    random: String,
}

impl ObjectName {
    pub fn new(device: &str, seq: i64) -> Self {
        let random = Uuid::now_v7().simple().to_string()[16..].to_owned();
        Self {
            device: device.to_owned(),
            seq,
            random,
        }
    }

    /// `None` for files that are not ours, such as another tool's conflict copies.
    pub fn parse(name: &str) -> Option<Self> {
        let mut parts = name.split('-');
        let (device, seq, random) = (parts.next()?, parts.next()?, parts.next()?);
        let hex = |s: &str, len: usize| {
            s.len() == len
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        };
        if parts.next().is_some() || !hex(device, 32) || !hex(seq, 16) || !hex(random, 16) {
            return None;
        }
        Some(Self {
            device: device.to_owned(),
            seq: i64::from_str_radix(seq, 16).ok()?,
            random: random.to_owned(),
        })
    }
}

impl std::fmt::Display for ObjectName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}-{:016x}-{}", self.device, self.seq, self.random)
    }
}

/// The keys and the identity of a vault.
#[derive(Clone, Debug)]
pub(crate) struct Vault {
    pub id: Uuid,
    pub key: VaultKey,
}

/// Associated data: ties a file to its vault, its path and its header.
fn aad(vault: Uuid, path: &str, header: &[u8]) -> Vec<u8> {
    let mut aad = format!("{}/{path}/", vault.simple()).into_bytes();
    aad.extend_from_slice(header);
    aad
}

fn header(format: u16, min_reader: u16) -> [u8; HEADER_LEN] {
    let mut out = [0; HEADER_LEN];
    out[..4].copy_from_slice(MAGIC);
    out[4..6].copy_from_slice(&format.to_le_bytes());
    out[6..].copy_from_slice(&min_reader.to_le_bytes());
    out
}

/// Split a file into header and sealed content, if this version can read it.
fn split(file: &[u8]) -> SyncResult<(&[u8; HEADER_LEN], &[u8])> {
    let Some((header, sealed)) = file.split_first_chunk::<HEADER_LEN>() else {
        return Err(malformed("file too short"));
    };
    if &header[..4] != MAGIC {
        return Err(malformed("not a vault file"));
    }
    if u16::from_le_bytes([header[6], header[7]]) > FORMAT {
        return Err(SyncError::NewerFormat);
    }
    Ok((header, sealed))
}

fn malformed(what: &str) -> SyncError {
    notechest_crypto::CryptoError::Malformed(what.into()).into()
}

/// Size a content of `len` bytes is padded to: steps of at most an eighth, 1 KiB minimum.
fn padded_len(len: usize) -> usize {
    let len = len.max(1024);
    let step = (len.next_power_of_two() / 16).max(1);
    len.div_ceil(step) * step
}

/// `length || data || zeros`.
fn pad(data: &[u8]) -> Zeroizing<Vec<u8>> {
    let mut out = Zeroizing::new(Vec::with_capacity(padded_len(data.len() + 8)));
    out.extend_from_slice(&(data.len() as u64).to_le_bytes());
    out.extend_from_slice(data);
    let len = padded_len(out.len());
    out.resize(len, 0);
    out
}

fn unpad(padded: &[u8]) -> SyncResult<&[u8]> {
    let (len, rest) = padded
        .split_first_chunk::<8>()
        .ok_or_else(|| malformed("padding"))?;
    usize::try_from(u64::from_le_bytes(*len))
        .ok()
        .and_then(|len| rest.get(..len))
        .ok_or_else(|| malformed("padding"))
}

impl Vault {
    /// Start a vault in an empty store.
    pub fn create(store: &dyn Store, vault: Self, recovery: &[u8]) -> SyncResult<Self> {
        if store.get(VAULT_FILE)?.is_some() {
            return Err(SyncError::VaultExists);
        }
        store.put(RECOVERY_FILE, recovery)?;
        let descriptor = Descriptor {
            app: "NoteChest".into(),
            format: FORMAT,
            vault: vault.id,
        };
        store.put(VAULT_FILE, &serde_json::to_vec(&descriptor)?)?;
        Ok(vault)
    }

    /// Which vault a store has.
    pub fn id_in(store: &dyn Store) -> SyncResult<Uuid> {
        let file = store.get(VAULT_FILE)?.ok_or(SyncError::NoVault)?;
        let descriptor: Descriptor = serde_json::from_slice(&file)?;
        if descriptor.format > FORMAT {
            return Err(SyncError::NewerFormat);
        }
        Ok(descriptor.vault)
    }

    /// The recovery file for this vault.
    pub fn seal_recovery(&self, phrase: &RecoveryPhrase, user: UserId) -> SyncResult<Vec<u8>> {
        let content = Zeroizing::new(serde_json::to_vec(&Recovery {
            key: self.key.to_base64(),
            user: user.to_string(),
        })?);
        let header = header(FORMAT, MIN_READER);
        let sealed = phrase.seal(&pad(&content), &aad(self.id, RECOVERY_FILE, &header))?;
        Ok([header.as_slice(), &sealed].concat())
    }

    /// Open a vault with its phrase. Returns it with its user and its recovery file.
    pub fn recover(
        store: &dyn Store,
        phrase: &RecoveryPhrase,
    ) -> SyncResult<(Self, UserId, Vec<u8>)> {
        let id = Self::id_in(store)?;
        let file = store.get(RECOVERY_FILE)?.ok_or(SyncError::NoVault)?;
        let (vault, user) = Self::open_recovery(id, &file, phrase)?;
        Ok((vault, user, file))
    }

    /// Open the recovery file of vault `id`.
    pub fn open_recovery(
        id: Uuid,
        file: &[u8],
        phrase: &RecoveryPhrase,
    ) -> SyncResult<(Self, UserId)> {
        let (header, sealed) = split(file)?;
        let padded = phrase
            .open(sealed, &aad(id, RECOVERY_FILE, header))
            .map_err(|_| SyncError::WrongPhrase)?;
        let content: Recovery = serde_json::from_slice(unpad(&padded)?)?;
        let user = content.user.parse().map_err(|_| malformed("user id"))?;
        let key = VaultKey::from_base64(&content.key)?;
        Ok((Self { id, key }, user))
    }

    /// Name of a device in object names.
    pub fn device_name(&self, device: DeviceId) -> String {
        self.key.name(&format!("device/{}", device.0))
    }

    /// Path of an attachment.
    pub fn blob_path(&self, id: &str) -> String {
        format!("{BLOBS}/{}", self.key.name(&format!("blob/{id}")))
    }

    /// Seal the content of the file at `path`.
    pub fn seal(&self, path: &str, content: &[u8]) -> SyncResult<Vec<u8>> {
        self.seal_as(path, content, header(FORMAT, MIN_READER))
    }

    fn seal_as(&self, path: &str, content: &[u8], header: [u8; HEADER_LEN]) -> SyncResult<Vec<u8>> {
        let sealed = self.key.seal(&pad(content), &aad(self.id, path, &header))?;
        Ok([header.as_slice(), &sealed].concat())
    }

    /// Open the file found at `path`.
    pub fn open(&self, path: &str, file: &[u8]) -> SyncResult<Zeroizing<Vec<u8>>> {
        let (header, sealed) = split(file)?;
        let padded = self.key.open(sealed, &aad(self.id, path, header))?;
        Ok(Zeroizing::new(unpad(&padded)?.to_vec()))
    }

    /// Seal an attachment for the file at `path`.
    pub fn seal_blob(&self, path: &str, blob: &SyncBlob) -> SyncResult<Vec<u8>> {
        let (mime, name, data) = blob;
        let meta = serde_json::to_vec(&(mime, name))?;
        let mut content = Zeroizing::new(Vec::with_capacity(meta.len() + data.len() + 8));
        content.extend_from_slice(&(meta.len() as u64).to_le_bytes());
        content.extend_from_slice(&meta);
        content.extend_from_slice(data);
        self.seal(path, &content)
    }

    /// Open an attachment.
    pub fn open_blob(&self, path: &str, file: &[u8]) -> SyncResult<SyncBlob> {
        let content = self.open(path, file)?;
        let meta = unpad(&content)?;
        let (mime, name) = serde_json::from_slice(meta)?;
        Ok((mime, name, content[8 + meta.len()..].to_vec()))
    }

    /// A file only a later version can read, for tests.
    #[cfg(test)]
    pub fn seal_from_the_future(&self, path: &str) -> SyncResult<Vec<u8>> {
        self.seal_as(path, b"{}", header(FORMAT + 1, FORMAT + 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault() -> Vault {
        Vault {
            id: Uuid::from_u128(7),
            key: VaultKey::from_base64("BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc=").unwrap(),
        }
    }

    #[test]
    fn a_file_opens_only_unchanged_and_in_its_place() {
        let vault = vault();
        let file = vault.seal("changes/a", b"text").unwrap();
        assert_eq!(vault.open("changes/a", &file).unwrap().as_slice(), b"text");
        assert!(vault.open("changes/b", &file).is_err());
        for i in 0..file.len() {
            let mut bad = file.clone();
            bad[i] ^= 1;
            assert!(vault.open("changes/a", &bad).is_err(), "byte {i}");
        }
        assert!(vault.open("changes/a", &file[..file.len() - 1]).is_err());
        let future = vault.seal_from_the_future("changes/a").unwrap();
        assert!(matches!(
            vault.open("changes/a", &future),
            Err(SyncError::NewerFormat)
        ));
    }

    #[test]
    fn sizes_hide_small_differences_at_a_bounded_cost() {
        assert_eq!(pad(b"").len(), pad(&[1; 900]).len());
        for len in [1, 1016, 1017, 5000, 70_000, 1_000_003] {
            let padded = pad(&vec![7; len]);
            assert_eq!(unpad(&padded).unwrap(), vec![7; len]);
            assert!(padded.len() <= (len + 8).max(1024) * 9 / 8 + 1, "{len}");
        }
        assert!(unpad(&[0xff; 16]).is_err() && unpad(b"abc").is_err());
    }

    #[test]
    fn attachments_keep_name_and_type() {
        let vault = vault();
        let blob: SyncBlob = ("image/png".into(), Some("ñ.png".into()), vec![1, 2, 3]);
        let path = vault.blob_path("id");
        let file = vault.seal_blob(&path, &blob).unwrap();
        assert_eq!(vault.open_blob(&path, &file).unwrap(), blob);
    }

    #[test]
    fn only_our_names_are_objects() {
        let name = ObjectName::new(&"a".repeat(32), 26);
        assert_eq!(ObjectName::parse(&name.to_string()), Some(name.clone()));
        assert!(name.to_string().contains("-000000000000001a-"));
        for bad in [
            "vault.json",
            "x",
            "a-b-c",
            &format!("{name}.sync-conflict-20261222-1"),
        ] {
            assert_eq!(ObjectName::parse(bad), None, "{bad}");
        }
    }

    /// Vaults written by any format stay readable.
    #[test]
    fn golden_file() {
        let old: Batch =
            serde_json::from_str(include_str!("../tests/golden/format1-change.json")).unwrap();
        let files: [(&[u8], Batch); 2] = [
            (include_bytes!("../tests/golden/format1-change"), old),
            (
                include_bytes!("../tests/golden/format2-change"),
                golden_batch(),
            ),
        ];
        for (file, expected) in files {
            let content = vault().open("changes/golden", file).unwrap();
            let batch: Batch = serde_json::from_slice(&content).unwrap();
            assert_eq!(batch, expected);
        }
        // And what is written today has the same fields.
        let json: serde_json::Value =
            serde_json::from_str(include_str!("../tests/golden/format2-change.json")).unwrap();
        assert_eq!(serde_json::to_value(golden_batch()).unwrap(), json);
    }

    fn golden_batch() -> Batch {
        serde_json::from_str(include_str!("../tests/golden/format2-change.json")).unwrap()
    }

    /// Writes the golden file. Run by hand, once per format.
    #[test]
    #[ignore = "writes the golden file"]
    fn write_golden_file() {
        let content = serde_json::to_vec(&golden_batch()).unwrap();
        let file = vault().seal("changes/golden", &content).unwrap();
        std::fs::write("tests/golden/format2-change", file).unwrap();
    }
}
