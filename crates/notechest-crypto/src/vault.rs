//! Keys of a sync vault: what leaves the device is sealed with them.
//!
//! A [`VaultKey`] is random and shared by a user's devices. Every object is encrypted with
//! XChaCha20-Poly1305 under a key derived from it, bound to the vault and to the object's
//! name, so a storage provider can neither read an object nor pass one off as another.
//! Names are keyed hashes: they reveal nothing about what they stand for.
//!
//! The [`RecoveryPhrase`] is 24 words (BIP-39, 256 random bits). It seals the vault key, so
//! a copy of the vault plus the phrase is enough to start over on a new device.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use zeroize::Zeroizing;

use crate::{CryptoError, CryptoResult, KEY_LEN, NONCE_LEN, random, random_secret};

// Domain-separation contexts. Changing any of them makes existing vaults unreadable.
const OBJECT_CONTEXT: &str = "NoteChest sync object v1";
const NAME_CONTEXT: &str = "NoteChest sync name v1";
const RECOVERY_CONTEXT: &str = "NoteChest sync recovery v1";

/// The secret shared by the devices of a vault. Zeroed on drop.
#[derive(Clone)]
pub struct VaultKey(Zeroizing<[u8; KEY_LEN]>);

impl std::fmt::Debug for VaultKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("VaultKey(..)")
    }
}

impl VaultKey {
    /// A fresh random key.
    pub fn generate() -> CryptoResult<Self> {
        Ok(Self(random_secret()?))
    }

    /// Base64 form, for the system's credential store.
    pub fn to_base64(&self) -> Zeroizing<String> {
        Zeroizing::new(B64.encode(self.0.as_ref()))
    }

    /// Read a key written by [`Self::to_base64`].
    pub fn from_base64(text: &str) -> CryptoResult<Self> {
        let bytes = Zeroizing::new(
            B64.decode(text)
                .map_err(|e| CryptoError::Malformed(format!("vault key: {e}")))?,
        );
        if bytes.len() != KEY_LEN {
            return Err(CryptoError::Malformed("vault key length".into()));
        }
        let mut key = Zeroizing::new([0u8; KEY_LEN]);
        key.copy_from_slice(&bytes);
        Ok(Self(key))
    }

    /// Encrypt an object. `aad` must identify it (vault and name) and is needed to open it.
    pub fn seal(&self, data: &[u8], aad: &[u8]) -> CryptoResult<Vec<u8>> {
        seal(&derive(OBJECT_CONTEXT, self.0.as_ref()), data, aad)
    }

    /// Decrypt an object sealed with [`Self::seal`] under the same `aad`.
    pub fn open(&self, sealed: &[u8], aad: &[u8]) -> CryptoResult<Zeroizing<Vec<u8>>> {
        open(&derive(OBJECT_CONTEXT, self.0.as_ref()), sealed, aad)
    }

    /// An opaque, stable name (32 hex digits) for `what`.
    pub fn name(&self, what: &str) -> String {
        let key = derive(NAME_CONTEXT, self.0.as_ref());
        blake3::keyed_hash(&key, what.as_bytes()).to_hex()[..32].to_owned()
    }
}

/// The 24 words that recover a vault. Zeroed on drop.
#[derive(Clone)]
pub struct RecoveryPhrase(Zeroizing<Vec<u8>>);

impl std::fmt::Debug for RecoveryPhrase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RecoveryPhrase(..)")
    }
}

impl RecoveryPhrase {
    /// Fresh random words.
    pub fn generate() -> CryptoResult<Self> {
        Ok(Self(Zeroizing::new(random_secret::<KEY_LEN>()?.to_vec())))
    }

    /// The words in `text` the way they are written in the list, whatever the keyboard made of
    /// them: lowercase, without the accents, numbers or punctuation it may have added, and one
    /// space between them.
    pub fn tidy(text: &str) -> Zeroizing<String> {
        let mut clean = Zeroizing::new(String::with_capacity(text.len()));
        for c in text.chars().flat_map(char::to_lowercase) {
            let c = match c {
                'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
                'é' | 'è' | 'ê' | 'ë' => 'e',
                'í' | 'ì' | 'î' | 'ï' => 'i',
                'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
                'ú' | 'ù' | 'û' | 'ü' => 'u',
                c => c,
            };
            // A combining accent belongs to the letter before it.
            if ('\u{300}'..='\u{36f}').contains(&c) {
                continue;
            }
            if c.is_alphabetic() {
                clean.push(c);
            } else if !clean.is_empty() && !clean.ends_with(' ') {
                clean.push(' ');
            }
        }
        if clean.ends_with(' ') {
            clean.pop();
        }
        clean
    }

    /// Read the words as typed (see [`Self::tidy`]). A mistyped word or a wrong order is
    /// detected (except for 1 in 256 random mistakes).
    pub fn parse(text: &str) -> CryptoResult<Self> {
        let clean = Self::tidy(text);
        let words = bip39::Mnemonic::parse_normalized(&clean)
            .map_err(|_| CryptoError::Malformed("recovery phrase".into()))?;
        let entropy = Zeroizing::new(words.to_entropy());
        if entropy.len() != KEY_LEN {
            return Err(CryptoError::Malformed("recovery phrase length".into()));
        }
        Ok(Self(entropy))
    }

    /// The words, separated by spaces.
    pub fn words(&self) -> CryptoResult<Zeroizing<String>> {
        bip39::Mnemonic::from_entropy(&self.0)
            .map(|m| Zeroizing::new(m.to_string()))
            .map_err(|_| CryptoError::Malformed("recovery phrase".into()))
    }

    /// Encrypt what is needed to join the vault. The words are random enough to need no
    /// slow key derivation.
    pub fn seal(&self, data: &[u8], aad: &[u8]) -> CryptoResult<Vec<u8>> {
        seal(&derive(RECOVERY_CONTEXT, &self.0), data, aad)
    }

    /// Decrypt data sealed with [`Self::seal`].
    pub fn open(&self, sealed: &[u8], aad: &[u8]) -> CryptoResult<Zeroizing<Vec<u8>>> {
        open(&derive(RECOVERY_CONTEXT, &self.0), sealed, aad)
    }
}

pub(crate) fn derive(context: &str, material: &[u8]) -> Zeroizing<[u8; KEY_LEN]> {
    Zeroizing::new(blake3::derive_key(context, material))
}

pub(crate) fn seal(key: &[u8; KEY_LEN], data: &[u8], aad: &[u8]) -> CryptoResult<Vec<u8>> {
    let nonce: [u8; NONCE_LEN] = random()?;
    let cipher = XChaCha20Poly1305::new_from_slice(key).map_err(|_| CryptoError::Decrypt)?;
    let ciphertext = cipher
        .encrypt(&XNonce::from(nonce), Payload { msg: data, aad })
        .map_err(|_| CryptoError::Decrypt)?;
    let mut out = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

pub(crate) fn open(
    key: &[u8; KEY_LEN],
    sealed: &[u8],
    aad: &[u8],
) -> CryptoResult<Zeroizing<Vec<u8>>> {
    let Some((nonce, ciphertext)) = sealed.split_first_chunk::<NONCE_LEN>() else {
        return Err(CryptoError::Malformed("sealed object too short".into()));
    };
    let cipher = XChaCha20Poly1305::new_from_slice(key).map_err(|_| CryptoError::Decrypt)?;
    cipher
        .decrypt(
            &XNonce::from(*nonce),
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| CryptoError::Decrypt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn objects_open_only_with_their_key_and_name() {
        let key = VaultKey::generate().unwrap();
        let sealed = key.seal(b"card", b"vault/a").unwrap();
        assert_eq!(key.open(&sealed, b"vault/a").unwrap().as_slice(), b"card");
        assert!(key.open(&sealed, b"vault/b").is_err());
        assert!(
            VaultKey::generate()
                .unwrap()
                .open(&sealed, b"vault/a")
                .is_err()
        );
        assert!(key.open(b"short", b"vault/a").is_err());
        let again = VaultKey::from_base64(&key.to_base64()).unwrap();
        assert_eq!(again.name("x"), key.name("x"));
        assert_ne!(key.name("x"), key.name("y"));
    }

    /// Vaults already on a disk or a server must stay readable.
    #[test]
    fn derivations_do_not_change() {
        let key = VaultKey(Zeroizing::new([7; KEY_LEN]));
        assert_eq!(key.name("device"), GOLDEN_NAME);
        let phrase = RecoveryPhrase(Zeroizing::new(vec![0; KEY_LEN]));
        let words = phrase.words().unwrap();
        assert!(words.starts_with("abandon abandon"));
        assert!(words.ends_with(" art"));
        assert_eq!(
            blake3::hash(derive(OBJECT_CONTEXT, key.0.as_ref()).as_ref()).to_hex()[..16],
            *GOLDEN_OBJECT
        );
        assert_eq!(
            blake3::hash(derive(RECOVERY_CONTEXT, &phrase.0).as_ref()).to_hex()[..16],
            *GOLDEN_RECOVERY
        );
    }
    const GOLDEN_NAME: &str = "63ace3e421af434758436a98aca28b1e";
    const GOLDEN_OBJECT: &str = "3d5f0f0ce90cbe4a";
    const GOLDEN_RECOVERY: &str = "1a9625a49a9b09a0";

    #[test]
    fn a_phrase_survives_being_typed() {
        let phrase = RecoveryPhrase::generate().unwrap();
        let words = phrase.words().unwrap();
        assert_eq!(words.split(' ').count(), 24);
        let typed = format!("  {}\n", words.to_uppercase().replace(' ', "  "));
        let sealed = phrase.seal(b"key", b"v").unwrap();
        let read = RecoveryPhrase::parse(&typed).unwrap();
        assert_eq!(read.open(&sealed, b"v").unwrap().as_slice(), b"key");
        let listed: String = (words.split(' ').enumerate())
            .map(|(i, w)| format!("{}. {}{},\n", i + 1, w[..1].to_uppercase(), &w[1..]))
            .collect();
        assert_eq!(*RecoveryPhrase::tidy(&listed), *words);
        assert_eq!(
            *RecoveryPhrase::tidy("  Fáculty   DOLL e\u{301}l. "),
            "faculty doll el"
        );
        assert!(RecoveryPhrase::parse("abandon abandon").is_err());
        assert!(RecoveryPhrase::parse("not words at all").is_err());
        assert!(!format!("{phrase:?}").contains(words.split(' ').next().unwrap()));
    }
}
