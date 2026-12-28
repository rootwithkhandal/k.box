//! Dev tool: runs the Inbox screen on the real display and measures the time between frames while
//! it scrolls 10,000 rows, opens threads, resizes the list, opens a tooltip and switches the theme.
//! Prints "BENCH <json>".
//! Usage: kbox-bench [rows] [scenario,scenario…] [soak options as JSON]

use cxx_qt_lib::{QByteArray, QGuiApplication, QQmlApplicationEngine, QUrl};

const DRIVER: &str = include_str!("bench.qml");

fn main() {
    if std::env::args().len() > 4 {
        eprintln!("usage: kbox-bench [rows] [scenario,scenario…] [soak options as JSON]");
        std::process::exit(64);
    }
    // SAFETY: no other thread exists yet.
    unsafe { kbox::memory::configure_heap() };
    // Engine warnings on stderr, as the app logs them; no log file.
    kbox::diagnostics::start_stderr();
    // The real desktop and its GPU path, as the app runs. Only the settings are kept apart, so the
    // list width the bench sets never reaches the real profile.
    // SAFETY: no other thread exists yet.
    unsafe {
        kbox::configure_rendering();
        kbox::platform::configure_controls_style(kbox::platform::current());
        kbox::platform::set_qt_env("QT_FORCE_STDERR_LOGGING", "1");
        std::env::set_var(
            "XDG_CONFIG_HOME",
            std::env::temp_dir().join("kbox-bench-config"),
        );
        std::env::set_var(
            "KBOX_HOME",
            std::env::temp_dir().join("kbox-bench-home"),
        );
        // The demo mail repeated to `rows` threads (16 per copy), through the real engine.
        let rows: usize = std::env::args()
            .nth(1)
            .and_then(|r| r.parse().ok())
            .unwrap_or(10_000);
        std::env::set_var("KBOX_DEMO_COPIES", rows.div_ceil(16).to_string());
    }
    // With `KBOX_DATA_DIR`, a copy of real mail in place of the demo: offline, so the bench
    // never reaches a server or reads the keyring. The soak (tools/soak.py) sets
    // `KBOX_BENCH_SYNC=1` with an empty folder: the Accounts it adds sync from a local IMAP
    // server, with a keyring of its own on the private bus.
    if let Some(data) = std::env::var_os("KBOX_DATA_DIR").filter(|d| !d.is_empty()) {
        kbox::service::set_mode(kbox::service::Mode::Real {
            data: data.into(),
            offline: std::env::var_os("KBOX_BENCH_SYNC").is_none_or(|v| v != "1"),
        });
    }
    kbox::init();
    let mut app = QGuiApplication::new();
    kbox::memory::start();
    kbox_ui::register_fonts();
    if let Some(app) = app.as_mut() {
        kbox::set_identity(app);
    }
    let mut engine = QQmlApplicationEngine::new();
    if let Some(mut engine) = engine.as_mut() {
        if kbox::qml_dev::from_source() {
            kbox::qml_dev::load_qml_from_source(engine.as_mut());
        }
        kbox::platform_qml::qobject::kbox_app_exit_on_failed_load(engine.as_mut());
        engine.load_data(
            &QByteArray::from(DRIVER),
            &QUrl::from("qrc:/kbox-bench/bench.qml"),
        );
    }
    std::process::exit(kbox::exec(app, engine));
}
