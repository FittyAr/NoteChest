//! What a phone does for the app, in place of what a desktop has: a window manager, file
//! dialogs with paths, and programs that open files.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use gpui_kit::App;
use zeroize::Zeroizing;

use crate::biometric::Refusal;

/// The system of a phone. The native project fills it in. Its functions may be called from
/// any thread; the ones about files block.
pub struct Host {
    /// The name the user's other devices see.
    pub device_name: String,
    /// The languages the user prefers, best first, as BCP 47 tags.
    pub languages: Vec<String>,
    /// A private folder for files that may be lost at any time.
    pub cache: PathBuf,
    /// Android drops the announcements of other devices unless an app asks for them. It
    /// costs battery: only while they are looked for.
    pub hear_announcements: fn(bool),
    /// Go to the background: what Back does when there is nothing to go back to.
    pub leave: fn(&mut App),
    /// End the app and start it again.
    pub restart: fn(),
    /// The app is dark (or light), for the icons in the bars of the system.
    pub dark: fn(bool),
    /// Let the user keep a copy of a file, under the given name, wherever they choose. Blocks
    /// until they have; `false` if they changed their mind.
    pub save_file: fn(&Path, &str) -> Result<bool, String>,
    /// Open a file with the app the user has for it. It has to be in [`Self::cache`].
    pub open_file: fn(&Path) -> Result<(), String>,
    /// The fingerprint or face of the user.
    pub biometric: Biometric,
    /// Whether Tailscale is on. Blocks.
    pub tailscale_on: fn() -> bool,
    /// Ask Tailscale to connect. Its own screen comes up if it needs the user. Blocks.
    pub connect_tailscale: fn() -> std::io::Result<()>,
}

/// Text that only opens with the user's fingerprint or face. Its functions block, some of them
/// until the user has answered. The first argument is the name of the key.
pub struct Biometric {
    /// Whether the phone has a sensor and the user has set it up.
    pub available: fn() -> bool,
    /// Seal a text with a new key.
    pub seal: fn(&str, &str) -> Result<String, Refusal>,
    /// Open what [`Self::seal`] returned.
    pub open: fn(&str, &str) -> Result<Zeroizing<String>, Refusal>,
    /// Throw the key away.
    pub forget: fn(&str),
}

static HOST: OnceLock<Host> = OnceLock::new();

pub(crate) fn set(host: Host) {
    notechest_i18n::set_system_languages(host.languages.clone());
    // A process hosts the app once.
    let _ = HOST.set(host);
}

/// The phone, or `None` on a desktop.
pub(crate) fn get() -> Option<&'static Host> {
    HOST.get()
}

/// Where files that may be lost go.
pub(crate) fn temp_dir() -> PathBuf {
    get().map_or_else(std::env::temp_dir, |h| h.cache.clone())
}

/// Open a file or a folder with the program the system has for it. Blocks.
pub(crate) fn open_file(path: &Path) -> std::io::Result<()> {
    match get() {
        Some(host) => (host.open_file)(path).map_err(std::io::Error::other),
        // `that` (not `that_detached`) reports when no application is associated with the
        // file type, e.g. a video format and no media player installed.
        None => open::that(path),
    }
}
