//! The code that links two devices.
//!
//! A [`LinkCode`] is shown on one device and typed on the other. It has 80 random bits, is
//! stretched with Argon2id, and is good for one use in a few minutes, so messages sealed with
//! it can be sent to a stranger: whoever does not know the code can neither read them nor
//! try codes at a useful speed. Each message is bound to the network identities of both ends,
//! which the connection verifies, so it is worth nothing to someone relaying it.

use zeroize::Zeroizing;

use crate::vault::{derive, open, seal};
use crate::{
    CryptoError, CryptoResult, KEY_LEN, M_COST, P_COST, T_COST, derive_key, random_secret,
};

const LINK_CONTEXT: &str = "NoteChest link message v1";
/// The code is random, so the salt only has to be ours.
const LINK_SALT: &[u8] = b"NoteChest link v1";
/// Crockford's Base32: no letters that look like digits.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const CODE_LEN: usize = 16;
const GROUP: usize = 4;

/// A code to link a device. Zeroed on drop.
#[derive(Clone, PartialEq, Eq)]
pub struct LinkCode(Zeroizing<String>);

impl std::fmt::Debug for LinkCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LinkCode(..)")
    }
}

impl LinkCode {
    /// A fresh random code.
    pub fn generate() -> CryptoResult<Self> {
        let random = random_secret::<CODE_LEN>()?;
        let code = random
            .iter()
            .map(|b| char::from(ALPHABET[usize::from(b % 32)]));
        Ok(Self(Zeroizing::new(code.collect())))
    }

    /// Read a code as typed: any case, with or without separators, and with letters taken
    /// for the digits they look like.
    pub fn parse(text: &str) -> CryptoResult<Self> {
        let mut code = Zeroizing::new(String::with_capacity(CODE_LEN));
        for c in text.chars().filter(|c| !c.is_whitespace() && *c != '-') {
            let c = match c.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                c => c,
            };
            if !c.is_ascii() || !ALPHABET.contains(&(c as u8)) || code.len() == CODE_LEN {
                return Err(CryptoError::Malformed("link code".into()));
            }
            code.push(c);
        }
        if code.len() != CODE_LEN {
            return Err(CryptoError::Malformed("link code length".into()));
        }
        Ok(Self(code))
    }

    /// The code in groups, to show it.
    pub fn text(&self) -> Zeroizing<String> {
        let mut out = Zeroizing::new(String::with_capacity(CODE_LEN + CODE_LEN / GROUP));
        for (i, c) in self.0.chars().enumerate() {
            if i > 0 && i % GROUP == 0 {
                out.push('-');
            }
            out.push(c);
        }
        out
    }

    /// The key for the messages. Slow (Argon2id): call it off the UI thread.
    pub fn key(&self) -> CryptoResult<LinkKey> {
        derive_key(&self.0, LINK_SALT, M_COST, T_COST, P_COST).map(LinkKey)
    }
}

/// Seals the messages of two devices being linked. Zeroed on drop.
#[derive(Clone)]
pub struct LinkKey(Zeroizing<[u8; KEY_LEN]>);

impl std::fmt::Debug for LinkKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LinkKey(..)")
    }
}

fn ends(from: &str, to: &str) -> Vec<u8> {
    format!("{from}/{to}").into_bytes()
}

impl LinkKey {
    /// Encrypt a message between two network identities.
    pub fn seal(&self, from: &str, to: &str, data: &[u8]) -> CryptoResult<Vec<u8>> {
        seal(
            &derive(LINK_CONTEXT, self.0.as_ref()),
            data,
            &ends(from, to),
        )
    }

    /// Decrypt a message sealed with [`Self::seal`] for the same ends.
    pub fn open(&self, from: &str, to: &str, sealed: &[u8]) -> CryptoResult<Zeroizing<Vec<u8>>> {
        open(
            &derive(LINK_CONTEXT, self.0.as_ref()),
            sealed,
            &ends(from, to),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_read_however_it_is_typed() {
        let code = LinkCode::generate().unwrap();
        let text = code.text();
        assert_eq!(text.len(), 19);
        assert_eq!(LinkCode::parse(&text).unwrap(), code);
        assert_eq!(LinkCode::parse(&text.to_lowercase()).unwrap(), code);
        assert_eq!(LinkCode::parse(&text.replace('-', " ")).unwrap(), code);
        let look = |t: &str| LinkCode::parse(t).unwrap();
        assert_eq!(look("OIL0 1234 5678 9ABC"), look("0110-1234-5678-9abc"));
        for bad in ["", "1234", "1234-1234-1234-123U", "1234-1234-1234-12345"] {
            assert!(LinkCode::parse(bad).is_err(), "{bad}");
        }
        assert_ne!(LinkCode::generate().unwrap(), code);
        assert_eq!(format!("{code:?}"), "LinkCode(..)");
    }

    #[test]
    fn a_message_opens_only_with_the_code_and_between_the_same_ends() {
        let key = LinkCode::parse("0123-4567-89AB-CDEF")
            .unwrap()
            .key()
            .unwrap();
        let sealed = key.seal("a", "b", b"hello").unwrap();
        assert_eq!(key.open("a", "b", &sealed).unwrap().as_slice(), b"hello");
        assert!(key.open("b", "a", &sealed).is_err());
        assert!(key.open("a", "c", &sealed).is_err());
        let other = LinkCode::parse("0123-4567-89AB-CDEG")
            .unwrap()
            .key()
            .unwrap();
        assert!(other.open("a", "b", &sealed).is_err());
    }
}
