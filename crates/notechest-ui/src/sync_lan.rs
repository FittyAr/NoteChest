//! What the window does about the network of the user's devices (`notechest-devices`).

use gpui_kit::component::{WindowExt as _, notification::Notification};
use gpui_kit::{App, AppContext as _, Window};
use notechest_devices::{self as devices, Entered};
use notechest_i18n::t;

use crate::sync;

/// Look every second at what happened in the network.
pub(crate) fn listen(window: &mut Window, cx: &mut App) {
    let Some(net) = sync::net(cx) else {
        return;
    };
    if !sync::is_signed_in(cx) {
        sync::disconnect(cx);
        return;
    }
    let news = net.news();
    if news.arrived {
        sync::arrived(window, cx);
    }
    if news.asks {
        window.push_notification(Notification::info(t("sync.lan.somebody_asks")), cx);
    }
    if news.redraw {
        cx.refresh_windows();
    }
    if news.call {
        sync::round(window, cx);
    }
    if let Some(moved) = news.moved {
        let task = cx.background_spawn(async move { net.tell(moved) });
        window
            .spawn(cx, async move |cx| {
                if task.await {
                    let _ = cx.update(sync::round);
                }
            })
            .detach();
    }
}

pub(crate) fn show_code(window: &mut Window, cx: &mut App) {
    let Some(net) = sync::net(cx) else {
        return;
    };
    let task = cx.background_spawn(async move { net.make_code() });
    window
        .spawn(cx, async move |cx| {
            let result = task.await;
            let _ = cx.update(|_, cx| {
                if let Err(e) = result {
                    sync::fail(devices::describe(&e), cx);
                }
                cx.refresh_windows();
            });
        })
        .detach();
}

/// Link this device with the one that shows a code. If this one has no vault, it joins.
pub(crate) fn link(
    entered: Entered,
    window: &mut Window,
    cx: &mut App,
    after: impl FnOnce(bool, &mut Window, &mut App) + 'static,
) {
    let setup = sync::setup(cx);
    sync::step(
        window,
        cx,
        move |db, me| {
            let welcome = sync::welcome_cards(db, me)?;
            devices::link(db, me, setup, &entered, &sync::device_name(), &welcome)
        },
        after,
    );
}

/// Stop syncing with a device.
pub(crate) fn remove(id: String, window: &mut Window, cx: &mut App) {
    let Some(net) = sync::net(cx) else {
        return;
    };
    let task = cx.background_spawn(async move { net.remove(&id) });
    window
        .spawn(cx, async move |cx| {
            let result = task.await;
            let _ = cx.update(|window, cx| {
                match result {
                    // The others hear of it.
                    Ok(()) => sync::round(window, cx),
                    Err(e) => sync::fail(devices::describe(&e), cx),
                }
                cx.refresh_windows();
            });
        })
        .detach();
}
