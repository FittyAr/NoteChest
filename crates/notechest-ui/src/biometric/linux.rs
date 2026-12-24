//! Fingerprint readers through `fprintd`. It only says whether the finger is right: it has no
//! key to seal the password with. So the password stays in memory, from the moment the user
//! types it until the app closes, and never gets to the disk.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, mpsc};
use std::time::{Duration, Instant};

use futures_lite::{StreamExt as _, future::block_on};
use parking_lot::Mutex;
use zbus::{Connection, OwnedObjectPath, Proxy};
use zeroize::Zeroizing;

use super::Refusal;

const SERVICE: &str = "net.reactivated.Fprint";
const DEVICE: &str = "net.reactivated.Fprint.Device";
/// How long to wait for a finger.
const PATIENCE: Duration = Duration::from_secs(30);
/// How many wrong fingers in a row.
const TRIES: u32 = 3;

static KEPT: LazyLock<Mutex<HashMap<String, Zeroizing<String>>>> = LazyLock::new(Mutex::default);
/// Raised to end the wait for a finger.
static CANCELLED: AtomicU64 = AtomicU64::new(0);

fn failed(e: impl std::fmt::Display) -> Refusal {
    Refusal::Failed(e.to_string())
}

async fn device(bus: &Connection) -> zbus::Result<Proxy<'static>> {
    let manager = Proxy::new(
        bus,
        SERVICE,
        "/net/reactivated/Fprint/Manager",
        "net.reactivated.Fprint.Manager",
    )
    .await?;
    let path: OwnedObjectPath = manager.call("GetDefaultDevice", &()).await?;
    Proxy::new(bus, SERVICE, path, DEVICE).await
}

/// Whether there is a reader, with a finger of this user.
pub fn available() -> bool {
    let fingers = async {
        let device = device(&Connection::system().await?).await?;
        // An empty name is the user who asks.
        device
            .call::<_, _, Vec<String>>("ListEnrolledFingers", &(""))
            .await
    };
    block_on(fingers).is_ok_and(|f| !f.is_empty())
}

fn ask(device: &Proxy<'_>, method: &str, what: &str) -> Result<(), Refusal> {
    block_on(device.call::<_, _, ()>(method, &(what))).map_err(failed)
}

/// Wait for the right finger.
fn verify() -> Result<(), Refusal> {
    let turn = CANCELLED.load(Ordering::SeqCst);
    let bus = block_on(Connection::system()).map_err(failed)?;
    let device = block_on(device(&bus)).map_err(failed)?;
    let (tell, results) = mpsc::channel();
    let mut signals = block_on(device.receive_signal("VerifyStatus")).map_err(failed)?;
    // It ends when the connection closes.
    std::thread::spawn(move || {
        while let Some(signal) = block_on(signals.next()) {
            let Ok(result) = signal.body().deserialize::<(String, bool)>() else {
                continue;
            };
            if tell.send(result).is_err() {
                break;
            }
        }
    });
    ask(&device, "Claim", "")?;
    let result = wait(&device, &results, turn);
    let _ = block_on(device.call::<_, _, ()>("Release", &()));
    let _ = block_on(bus.close());
    result
}

fn wait(
    device: &Proxy<'_>,
    results: &mpsc::Receiver<(String, bool)>,
    turn: u64,
) -> Result<(), Refusal> {
    let start = Instant::now();
    for _ in 0..TRIES {
        ask(device, "VerifyStart", "any")?;
        let result = loop {
            if CANCELLED.load(Ordering::SeqCst) != turn || start.elapsed() > PATIENCE {
                break None;
            }
            match results.recv_timeout(Duration::from_millis(200)) {
                // Otherwise the finger was not read well, and the reader goes on.
                Ok((result, true)) => break Some(result),
                Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(e) => break Some(e.to_string()),
            }
        };
        let _ = block_on(device.call::<_, _, ()>("VerifyStop", &()));
        match result.as_deref() {
            Some("verify-match") => return Ok(()),
            Some("verify-no-match") => {}
            Some(other) => return Err(failed(other)),
            None => return Err(Refusal::Cancelled),
        }
    }
    Err(Refusal::NoMatch)
}

pub fn seal(user: &str, secret: &str) -> Result<String, Refusal> {
    verify()?;
    keep(user, secret);
    Ok(String::new())
}

pub fn open(user: &str, _sealed: &str) -> Result<Zeroizing<String>, Refusal> {
    if kept(user).is_none() {
        return Err(Refusal::Cancelled);
    }
    verify()?;
    kept(user).ok_or(Refusal::Cancelled)
}

pub fn forget(user: &str) {
    KEPT.lock().remove(user);
}

/// Stop waiting for a finger.
pub fn cancel() {
    CANCELLED.fetch_add(1, Ordering::SeqCst);
}

/// What is kept for a user.
pub fn kept(user: &str) -> Option<Zeroizing<String>> {
    KEPT.lock().get(user).cloned()
}

/// Keep what the system gives back once the finger is right.
pub fn keep(user: &str, secret: &str) {
    KEPT.lock()
        .insert(user.to_owned(), Zeroizing::new(secret.to_owned()));
}
