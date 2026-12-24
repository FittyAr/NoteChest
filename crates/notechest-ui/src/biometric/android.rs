//! The fingerprint or face of a phone, through the native project. The password is sealed with
//! a key of the Android Keystore that only opens with them.

use zeroize::Zeroizing;

use super::Refusal;

pub fn available() -> bool {
    crate::host::get().is_some_and(|h| (h.biometric.available)())
}

fn missing() -> Refusal {
    Refusal::Failed("no host".into())
}

pub fn seal(user: &str, secret: &str) -> Result<String, Refusal> {
    let host = crate::host::get().ok_or_else(missing)?;
    (host.biometric.seal)(user, secret)
}

pub fn open(user: &str, sealed: &str) -> Result<Zeroizing<String>, Refusal> {
    let host = crate::host::get().ok_or_else(missing)?;
    (host.biometric.open)(user, sealed)
}

pub fn forget(user: &str) {
    if let Some(host) = crate::host::get() {
        (host.biometric.forget)(user);
    }
}

/// The dialog of the system covers the app and has its way out.
pub fn cancel() {}
