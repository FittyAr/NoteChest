//! What Android does for the app: network announcements, names, and files that leave it.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use gpui::App;
use gpui_mobile::android::jni as host;
use gpui_mobile::{StatusBarContentStyle, SystemChromeStyle, set_system_chrome};
use jni::objects::{JObject, JString, JValue};
use jni::refs::Global;
use jni::strings::JNIStr;
use jni::{jni_sig, jni_str};
use notechest_ui::{Biometric, Host, Refusal, t};
use zeroize::Zeroizing;

/// `cache`: the private folder of the app for files that may be lost.
pub fn host(cache: PathBuf) -> Host {
    prepare_certificates();
    prepare_secrets();
    Host {
        device_name: device_name(),
        languages: match call("ar.fittyar.notechest.Languages", jni_str!("all"), &[""]) {
            Ok(tags) => tags
                .unwrap_or_default()
                .split(',')
                .map(str::to_owned)
                .collect(),
            Err(e) => {
                log::warn!("languages of the system: {e}");
                Vec::new()
            }
        },
        cache,
        hear_announcements,
        leave,
        restart,
        dark,
        save_file,
        open_file,
        biometric: Biometric {
            available: || matches!(call(BIOMETRIC, jni_str!("available"), &[""]), Ok(Some(_))),
            seal: |user, text| {
                ask_biometric(jni_str!("seal"), user, text).map(|sealed| sealed.to_string())
            },
            open: |user, sealed| ask_biometric(jni_str!("open"), user, sealed),
            forget: |user| match call(BIOMETRIC, jni_str!("forget"), &[&key(user)]) {
                Ok(None) => {}
                Ok(Some(e)) | Err(e) => log::warn!("forget a key: {e}"),
            },
        },
        tailscale_on: || matches!(call(TAILSCALE, jni_str!("on"), &[""]), Ok(Some(_))),
        connect_tailscale: || match call(TAILSCALE, jni_str!("connect"), &[""]) {
            Ok(None) => Ok(()),
            Ok(Some(e)) | Err(e) => Err(std::io::Error::other(e)),
        },
    }
}

const BIOMETRIC: &str = "ar.fittyar.notechest.Biometric";
const TAILSCALE: &str = "ar.fittyar.notechest.Tailscale";

/// The key of a user in the Android Keystore.
fn key(user: &str) -> String {
    format!("notechest-biometric-{user}")
}

/// Seal or open a text. The dialog of the system asks for the user.
fn ask_biometric(what: &JNIStr, user: &str, text: &str) -> Result<Zeroizing<String>, Refusal> {
    let (title, cancel) = (t("biometric.prompt"), t("biometric.use_password"));
    let answer = call(BIOMETRIC, what, &[&key(user), text, &title, &cancel])
        .map_err(Refusal::Failed)?
        .map(Zeroizing::new)
        .ok_or(Refusal::Cancelled)?;
    match answer.as_str() {
        "changed" => Err(Refusal::Changed),
        "nomatch" => Err(Refusal::NoMatch),
        other => match other.strip_prefix('=') {
            Some(text) => Ok(Zeroizing::new(text.to_owned())),
            None => Err(Refusal::Failed(other.to_owned())),
        },
    }
}

fn warn(what: &str, result: Result<(), String>) {
    if let Err(e) = result {
        log::warn!("{what}: {e}");
    }
}

/// Servers are checked with Android's own certificate authorities, through its classes.
fn prepare_certificates() {
    let done = host::with_env(|env| {
        let activity = host::activity(env)?;
        let app = env
            .call_method(
                &activity,
                jni_str!("getApplicationContext"),
                jni_sig!("()Landroid/content/Context;"),
                &[],
            )
            .and_then(|v| v.l())
            .map_err(|e| e.to_string())?;
        rustls_platform_verifier::android::init_with_env(env, app).map_err(|e| e.to_string())
    });
    warn("prepare the certificates", done);
}

/// Where the app keeps the sync key and the keys of AI services.
fn prepare_secrets() {
    match android_native_keyring_store::Store::new() {
        Ok(store) => keyring_core::set_default_store(store),
        Err(e) => log::warn!("credential store: {e}"),
    }
}

/// The name the user gave the phone, or its model.
fn device_name() -> String {
    let name = host::with_env(|env| {
        let activity = host::activity(env)?;
        (|| {
            let resolver = env
                .call_method(
                    &activity,
                    jni_str!("getContentResolver"),
                    jni_sig!("()Landroid/content/ContentResolver;"),
                    &[],
                )?
                .l()?;
            let key = JString::new(env, "device_name")?;
            let name = env
                .call_static_method(
                    jni_str!("android/provider/Settings$Global"),
                    jni_str!("getString"),
                    jni_sig!(
                        "(Landroid/content/ContentResolver;Ljava/lang/String;)Ljava/lang/String;"
                    ),
                    &[JValue::Object(&resolver), JValue::Object(&key)],
                )?
                .l()?;
            if !name.is_null() {
                return Ok(host::get_string(env, &name));
            }
            let model = env
                .get_static_field(
                    jni_str!("android/os/Build"),
                    jni_str!("MODEL"),
                    jni_sig!("Ljava/lang/String;"),
                )?
                .l()?;
            Ok(host::get_string(env, &model))
        })()
        .map_err(|e: jni::errors::Error| e.to_string())
    });
    let name: String = name
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(60)
        .collect();
    if name.trim().is_empty() {
        "Android".into()
    } else {
        name
    }
}

/// Wi-Fi drops multicast, how devices announce themselves, unless an app holds this lock.
fn hear_announcements(on: bool) {
    static LOCK: OnceLock<Option<Global<JObject<'static>>>> = OnceLock::new();
    let done = host::with_env(|env| {
        let activity = host::activity(env)?;
        let lock = LOCK.get_or_init(|| {
            (|| {
                let app = env
                    .call_method(
                        &activity,
                        jni_str!("getApplicationContext"),
                        jni_sig!("()Landroid/content/Context;"),
                        &[],
                    )?
                    .l()?;
                let wifi = JString::new(env, "wifi")?;
                let wifi = env
                    .call_method(
                        &app,
                        jni_str!("getSystemService"),
                        jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
                        &[JValue::Object(&wifi)],
                    )?
                    .l()?;
                let tag = JString::new(env, "notechest")?;
                let lock = env
                    .call_method(
                        &wifi,
                        jni_str!("createMulticastLock"),
                        jni_sig!(
                            "(Ljava/lang/String;)Landroid/net/wifi/WifiManager$MulticastLock;"
                        ),
                        &[JValue::Object(&tag)],
                    )?
                    .l()?;
                // Asked for twice, one release is enough.
                env.call_method(
                    &lock,
                    jni_str!("setReferenceCounted"),
                    jni_sig!("(Z)V"),
                    &[JValue::Bool(false)],
                )?;
                env.new_global_ref(lock)
            })()
            .inspect_err(|e: &jni::errors::Error| log::warn!("multicast lock: {e}"))
            .ok()
        });
        let Some(lock) = lock else {
            return Ok(());
        };
        let method = if on {
            jni_str!("acquire")
        } else {
            jni_str!("release")
        };
        env.call_method(lock, method, jni_sig!("()V"), &[])
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
    warn("network announcements", done);
}

/// Like the system's own back button on a root screen: go to the background, stay alive.
fn leave(_: &mut App) {
    let left = host::with_env(|env| {
        let activity = host::activity(env)?;
        env.call_method(
            &activity,
            jni_str!("moveTaskToBack"),
            jni_sig!("(Z)Z"),
            &[JValue::Bool(true)],
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
    });
    warn("leave the app", left);
}

/// The icons of the system bars have to contrast with the background of the app.
fn dark(dark: bool) {
    set_system_chrome(&SystemChromeStyle {
        status_bar_style: if dark {
            StatusBarContentStyle::Light
        } else {
            StatusBarContentStyle::Dark
        },
        ..Default::default()
    });
}

/// Call a static method of one of our classes that takes the Activity and strings, and
/// returns a string or null: one, two or four strings.
fn call(class: &str, method: &JNIStr, args: &[&str]) -> Result<Option<String>, String> {
    host::with_env(|env| {
        let activity = host::activity(env)?;
        let class = host::find_app_class(env, class)?;
        let mut strings = Vec::new();
        for arg in args {
            strings.push(JString::new(env, *arg).map_err(|e| e.to_string())?);
        }
        let mut values = vec![JValue::Object(&activity)];
        values.extend(strings.iter().map(|s| JValue::Object(s)));
        let signature = match args.len() {
            1 => jni_sig!("(Landroid/app/Activity;Ljava/lang/String;)Ljava/lang/String;"),
            2 => jni_sig!(
                "(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"
            ),
            _ => jni_sig!(
                "(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"
            ),
        };
        let result = env
            .call_static_method(&class, method, signature, &values)
            .and_then(|v| v.l())
            .map_err(|e| {
                env.exception_clear();
                e.to_string()
            })?;
        Ok((!result.is_null()).then(|| host::get_string(env, &result)))
    })
}

fn save_file(path: &Path, name: &str) -> Result<bool, String> {
    let path = path.to_str().ok_or("bad path")?;
    match call(
        "ar.fittyar.notechest.SaveFile",
        jni_str!("save"),
        &[path, name],
    )? {
        None => Ok(false),
        Some(error) if error.is_empty() => Ok(true),
        Some(error) => Err(error),
    }
}

fn open_file(path: &Path) -> Result<(), String> {
    let path = path.to_str().ok_or("bad path")?;
    match call(
        "ar.fittyar.notechest.OpenedFiles",
        jni_str!("open"),
        &[path],
    )? {
        None => Ok(()),
        Some(error) => Err(error),
    }
}

/// Ask Android to open the app again and end this process, so that a new one does it.
fn restart() {
    let asked = host::with_env(|env| {
        let activity = host::activity(env)?;
        (|| {
            let component = env
                .call_method(
                    &activity,
                    jni_str!("getComponentName"),
                    jni_sig!("()Landroid/content/ComponentName;"),
                    &[],
                )?
                .l()?;
            let intent = env
                .call_static_method(
                    jni_str!("android/content/Intent"),
                    jni_str!("makeRestartActivityTask"),
                    jni_sig!("(Landroid/content/ComponentName;)Landroid/content/Intent;"),
                    &[JValue::Object(&component)],
                )?
                .l()?;
            env.call_method(
                &activity,
                jni_str!("startActivity"),
                jni_sig!("(Landroid/content/Intent;)V"),
                &[JValue::Object(&intent)],
            )
            .map(|_| ())
        })()
        .map_err(|e: jni::errors::Error| e.to_string())
    });
    warn("restart", asked);
    std::process::exit(0);
}
