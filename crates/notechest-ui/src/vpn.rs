//! Tailscale, for those whose devices find each other through it. When it is off they do not,
//! and nothing else says why: tell the user, or connect it.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::dialog::DialogButtonProps;
use gpui_kit::component::{WindowExt as _, notification::Notification, v_flex};
use gpui_kit::{App, AppContext as _, Global, ParentElement as _, Styled as _, Window, px};
use notechest_devices::Net;
use notechest_editor::touch;
use notechest_i18n::{t, t_args};
use serde::{Deserialize, Serialize};

use crate::local_config::LocalPreferences;
use crate::sync;
use crate::workspace::Workspace;

/// How long Tailscale may take to connect.
const PATIENCE: Duration = Duration::from_secs(20);

/// What to do when Tailscale is off and a device was not found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WhenOff {
    #[default]
    Ask,
    Connect,
    Nothing,
}

#[derive(Default)]
struct Vpn {
    /// The user knows that it is off. Once it was on again, the next time is news.
    told: bool,
    connecting: bool,
}

impl Global for Vpn {}

fn state(cx: &mut App) -> &mut Vpn {
    if !cx.has_global::<Vpn>() {
        cx.set_global(Vpn::default());
    }
    cx.global_mut::<Vpn>()
}

/// Whether Tailscale is on. Blocks on a phone.
fn is_on(net: Option<&Arc<Net>>) -> bool {
    match crate::host::get() {
        // Mobile carriers use the same addresses.
        Some(host) => (host.tailscale_on)(),
        None => net.is_some_and(|n| n.in_vpn()),
    }
}

/// After a round: see whether somebody was not found because Tailscale is off.
pub(crate) fn check(window: &mut Window, cx: &mut App) {
    let Some(net) = sync::net(cx) else {
        return;
    };
    let task = cx.background_spawn(async move {
        let missed = net.missed_in_vpn();
        // Do not bother the system if everybody was there.
        let off = !missed.is_empty() && !is_on(Some(&net));
        (missed, off)
    });
    window
        .spawn(cx, async move |cx| {
            let (missed, off) = task.await;
            let _ = cx.update(|window, cx| {
                if !off {
                    state(cx).told = false;
                    return;
                }
                let when_off = LocalPreferences::snapshot(cx).when_tailscale_off;
                // Over the sign-in, or over something the user is doing, it can wait.
                if when_off == WhenOff::Nothing
                    || state(cx).told
                    || state(cx).connecting
                    || Workspace::current(cx).is_none()
                    || window.has_active_dialog(cx)
                {
                    return;
                }
                state(cx).told = true;
                if when_off == WhenOff::Connect {
                    connect(window, cx);
                } else {
                    let missed = missed.join(", ");
                    ask(t_args("tailscale.is_off", &[("name", &missed)]), window, cx);
                }
            });
        })
        .detach();
}

fn ask(body: String, window: &mut Window, cx: &mut App) {
    let always = cx.new(|cx| LocalPreferences::snapshot(cx).when_tailscale_off == WhenOff::Connect);
    window.open_dialog(cx, move |dialog, _, cx| {
        let (toggled, chosen) = (always.clone(), always.clone());
        dialog
            .title(t("tailscale.title"))
            .child(
                v_flex()
                    .gap(px(12.))
                    .w_full()
                    .max_w(px(420.))
                    .child(crate::widgets::paragraph(body.clone()))
                    .child(
                        touch::checkbox("tailscale-always")
                            .label(t("tailscale.always"))
                            .checked(*always.read(cx))
                            .on_click(move |on: &bool, _, cx| {
                                let on = *on;
                                toggled.update(cx, |a, cx| {
                                    *a = on;
                                    cx.notify();
                                });
                            }),
                    ),
            )
            .button_props(
                DialogButtonProps::default()
                    .ok_text(t("tailscale.connect"))
                    .cancel_text(t("common.cancel"))
                    .show_cancel(true),
            )
            .footer(crate::dialogs::footer(t("tailscale.connect"), false))
            .on_ok(move |_, window, cx| {
                let when_off = if *chosen.read(cx) {
                    WhenOff::Connect
                } else {
                    WhenOff::Ask
                };
                LocalPreferences::change(cx, |c| c.when_tailscale_off = when_off);
                connect(window, cx);
                true
            })
    });
}

/// Connect Tailscale, and look for the devices again.
pub(crate) fn connect(window: &mut Window, cx: &mut App) {
    if std::mem::replace(&mut state(cx).connecting, true) {
        return;
    }
    state(cx).told = true;
    window.push_notification(Notification::info(t("tailscale.connecting")), cx);
    let executor = cx.background_executor().clone();
    let net = sync::net(cx);
    let task = cx.background_spawn(async move {
        let asked = match crate::host::get() {
            Some(host) => (host.connect_tailscale)(),
            None => start(),
        };
        if let Err(e) = asked {
            tracing::warn!("Tailscale: {e}");
            return false;
        }
        for _ in 0..PATIENCE.as_secs() {
            if is_on(net.as_ref()) {
                return true;
            }
            executor.timer(Duration::from_secs(1)).await;
        }
        false
    });
    window
        .spawn(cx, async move |cx| {
            let on = task.await;
            let _ = cx.update(|window, cx| {
                state(cx).connecting = false;
                if on {
                    state(cx).told = false;
                    sync::reconnect(window, cx);
                } else if window.is_window_active() && !window.has_active_dialog(cx) {
                    // On a phone, the user may still be in Tailscale, which asked something.
                    let key = match () {
                        () if cfg!(target_os = "linux") => "tailscale.failed_linux",
                        () => "tailscale.failed",
                    };
                    ask(t(key), window, cx);
                }
            });
        })
        .detach();
}

/// Connect the Tailscale of a computer. Blocks for as long as it takes.
#[cfg(not(target_os = "android"))]
fn start() -> std::io::Result<()> {
    use std::process::{Command, Stdio};

    let quiet = |command: &mut Command| {
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    };
    #[cfg(windows)]
    let program = {
        let programs = std::env::var_os("ProgramFiles").unwrap_or("C:\\Program Files".into());
        let folder = std::path::PathBuf::from(programs).join("Tailscale");
        // Without its window, Tailscale does not stay connected.
        quiet(&mut Command::new(folder.join("tailscale-ipn.exe")))?;
        folder.join("tailscale.exe")
    };
    #[cfg(not(windows))]
    let program = "tailscale";
    let mut command = Command::new(program);
    // Without options: with any, it wants to hear all the others in use again.
    command.arg("up");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = quiet(&mut command)?;
    let start = std::time::Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() {
                Ok(())
            } else {
                Err(std::io::Error::other(status.to_string()))
            };
        }
        if start.elapsed() > PATIENCE {
            // It waits for the user to sign in to Tailscale.
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[cfg(target_os = "android")]
fn start() -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}
