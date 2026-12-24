//! Android entry point: a GPUI window that hosts the app of `notechest-ui`.
#![cfg(target_os = "android")]

mod system;

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui::Application;
use gpui_mobile::android::jni;

static STARTED: AtomicBool = AtomicBool::new(false);

#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            // The network libraries log every packet with the address it goes to: too much for
            // the phone's log, and nothing that belongs in it.
            .with_filter(
                android_logger::FilterBuilder::new()
                    .parse(
                        "info,iroh=warn,noq=warn,netwatch=warn,portmapper=warn,\
                         swarm_discovery=warn,gpui_mobile=warn,tracing::span=warn",
                    )
                    .build(),
            )
            .with_tag("notechest"),
    );
    if STARTED.swap(true, Ordering::AcqRel) {
        // Android recreated the Activity (new language, for example) while the first one is still
        // closing. GPUI cannot start twice in a process: let the first save its work and end the
        // process, and Android opens the Activity again in a new one.
        log::info!("activity recreated: waiting for the process to restart");
        std::thread::sleep(Duration::from_secs(3));
        std::process::exit(0);
    }
    jni::install_panic_hook();
    let _platform = jni::init_platform(&app);
    let Some(platform) = jni::shared_platform() else {
        log::error!("no platform");
        return;
    };
    // Private to the app; the manifest keeps it out of Android's cloud backup.
    let Some(data) = app.internal_data_path() else {
        log::error!("no data folder");
        return;
    };
    // The parent of the data folder is the app's own; Android empties `cache` when it needs room.
    let cache = data.parent().unwrap_or(&data).join("cache");
    if let Err(e) = std::fs::create_dir_all(&cache) {
        log::warn!("cache folder: {e}");
    }
    notechest_ui::run_on(
        Application::with_platform(platform.into_rc()),
        data.join("data"),
        system::host(cache),
    );
    // The Activity was destroyed. gpui-mobile keeps global state that a second window in this
    // process could not use, so the next launch has to start clean.
    std::process::exit(0);
}
