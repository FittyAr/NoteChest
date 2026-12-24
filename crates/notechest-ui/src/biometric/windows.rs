//! Windows Hello. The password is sealed with a key made from a signature that only Windows
//! Hello can give: RSA with PKCS #1 v1.5, which is always the same for the same text.

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD as B64;
use notechest_crypto::VaultKey;
use sha2::{Digest as _, Sha256};
use windows::Security::Credentials::{
    KeyCredential, KeyCredentialCreationOption, KeyCredentialManager, KeyCredentialRetrievalResult,
    KeyCredentialStatus,
};
use windows::Security::Cryptography::CryptographicBuffer;
use windows::core::{Array, HSTRING};
use zeroize::{Zeroize as _, Zeroizing};

use super::Refusal;

const CHALLENGE: usize = 32;

fn failed(e: impl std::fmt::Display) -> Refusal {
    Refusal::Failed(e.to_string())
}

fn name(user: &str) -> HSTRING {
    HSTRING::from(format!("NoteChest {user}"))
}

fn check(status: KeyCredentialStatus) -> Result<(), Refusal> {
    match status {
        KeyCredentialStatus::Success => Ok(()),
        KeyCredentialStatus::UserCanceled | KeyCredentialStatus::UserPrefersPassword => {
            Err(Refusal::Cancelled)
        }
        KeyCredentialStatus::NotFound => Err(Refusal::Changed),
        other => Err(Refusal::Failed(format!("Windows Hello: {}", other.0))),
    }
}

fn credential(result: KeyCredentialRetrievalResult) -> Result<KeyCredential, Refusal> {
    check(result.Status().map_err(failed)?)?;
    result.Credential().map_err(failed)
}

/// The key that belongs to `challenge`. Windows asks for the user.
fn key(credential: &KeyCredential, challenge: &[u8]) -> Result<VaultKey, Refusal> {
    let data = CryptographicBuffer::CreateFromByteArray(challenge).map_err(failed)?;
    let signed = credential
        .RequestSignAsync(&data)
        .and_then(|o| o.join())
        .map_err(failed)?;
    check(signed.Status().map_err(failed)?)?;
    let mut signature = Array::<u8>::new();
    CryptographicBuffer::CopyToByteArray(&signed.Result().map_err(failed)?, &mut signature)
        .map_err(failed)?;
    let digest = Zeroizing::new(<[u8; 32]>::from(Sha256::digest(&signature[..])));
    signature.zeroize();
    VaultKey::from_base64(&Zeroizing::new(B64.encode(digest.as_slice()))).map_err(failed)
}

pub fn available() -> bool {
    KeyCredentialManager::IsSupportedAsync()
        .and_then(|o| o.join())
        .unwrap_or(false)
}

pub fn seal(user: &str, secret: &str) -> Result<String, Refusal> {
    let made = KeyCredentialManager::RequestCreateAsync(
        &name(user),
        KeyCredentialCreationOption::ReplaceExisting,
    )
    .and_then(|o| o.join())
    .map_err(failed)?;
    let mut challenge = Vec::with_capacity(CHALLENGE);
    for _ in 0..CHALLENGE / 16 {
        challenge.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
    }
    let sealed = key(&credential(made)?, &challenge)?
        .seal(secret.as_bytes(), user.as_bytes())
        .map_err(failed)?;
    challenge.extend(sealed);
    Ok(B64.encode(challenge))
}

pub fn open(user: &str, sealed: &str) -> Result<Zeroizing<String>, Refusal> {
    let sealed = B64.decode(sealed).map_err(|_| Refusal::Changed)?;
    let (challenge, sealed) = sealed.split_at_checked(CHALLENGE).ok_or(Refusal::Changed)?;
    let found = KeyCredentialManager::OpenAsync(&name(user))
        .and_then(|o| o.join())
        .map_err(failed)?;
    let secret = key(&credential(found)?, challenge)?
        .open(sealed, user.as_bytes())
        .map_err(|_| Refusal::Changed)?;
    let text = std::str::from_utf8(&secret).map_err(|_| Refusal::Changed)?;
    Ok(Zeroizing::new(text.to_owned()))
}

pub fn forget(user: &str) {
    let gone = KeyCredentialManager::DeleteAsync(&name(user)).and_then(|o| o.join());
    if let Err(e) = gone {
        tracing::info!("Windows Hello key: {e}");
    }
}

/// Windows shows a window of its own, with its way out.
pub fn cancel() {}
