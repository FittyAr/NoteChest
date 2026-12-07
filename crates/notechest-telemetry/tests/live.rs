//! Sends a real report and ping to an Atalaya server. Ignored by default; run with
//! `NOTECHEST_TELEMETRY_DSN=https://<key>@<host>/<id> cargo test -p notechest-telemetry -- --ignored`.

use std::time::{Duration, Instant};

use tracing_subscriber::prelude::*;

#[test]
#[ignore = "needs NOTECHEST_TELEMETRY_DSN and network access"]
fn sends_a_panic_an_error_and_a_ping() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("telemetry.json"),
        br#"{"version":1,"consent":{"crash_reports":true,"usage_stats":true}}"#,
    )
    .unwrap();
    notechest_telemetry::init(dir.path());
    assert!(
        notechest_telemetry::available(),
        "set NOTECHEST_TELEMETRY_DSN"
    );
    let _sub = tracing_subscriber::registry()
        .with(notechest_telemetry::layer())
        .set_default();
    notechest_telemetry::set_channel("test");

    std::panic::set_hook(Box::new(notechest_telemetry::record_panic));
    let _ = std::panic::catch_unwind(|| {
        let text = String::from("Mi diario secreto");
        panic!("live test panic for `{text}` at /home/someone/notes.txt");
    });
    let _ = std::panic::take_hook();
    tracing::error!(target: "notechest_live_test", tool = "private title", "live test error: {}", "\"quoted secret\"");
    notechest_telemetry::ping("es");

    let pending = dir.path().join("telemetry").join("pending");
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let left = std::fs::read_dir(&pending).map(|d| d.count()).unwrap_or(0);
        let stored = std::fs::read_to_string(dir.path().join("telemetry.json")).unwrap();
        if left == 0 && stored.contains("last_ping_day\": ") && !stored.contains("null") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "not delivered: {left} pending, {stored}"
        );
        std::thread::sleep(Duration::from_millis(200));
    }
}
