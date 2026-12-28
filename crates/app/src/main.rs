// Windows: a release build is a GUI program, so no console window opens beside it. Its
// standard handles still reach a parent that gave it pipes (an agent's `kbox mcp`). A debug
// build keeps its console, for the log.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QUrl};

const MAIN_QML: &str = "qrc:/qt/qml/KBox/qml/Main.qml";

/// The version this binary reports: the release's (the release build sets `KBOX_VERSION`),
/// else the workspace manifest's placeholder. Only this file reads the variable: a new version
/// compiles main.rs again and nothing else, so the compile cache serves every crate.
const VERSION: &str = match option_env!("KBOX_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

fn main() {
    // SAFETY: no other thread exists yet.
    unsafe { kbox::memory::configure_heap() };
    kbox::platform::current().name_process();
    kbox_core::set_version(VERSION);
    // `kbox mcp --key <key>`: an agent's MCP on stdio, relayed to the running k.box. It
    // writes nothing to stdout but MCP, so it runs before the log starts.
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        let args: Vec<String> = std::env::args().skip(2).collect();
        std::process::exit(kbox::agents::relay(&args));
    }
    // Before anything else (docs/adr/0017): an install hook exits here, and an update that the
    // last run downloaded but did not apply is applied now (the new version then starts). A
    // package install, or a build with KBOX_DISABLE_AUTOUPDATE=1, runs no Velopack code.
    // It runs before the log: the log's first line asks `install::kind()`, which decides once,
    // and before this call every release was a source build that never checked for updates.
    #[cfg(feature = "updater")]
    if !kbox::install::autoupdate_disabled() && !kbox::install::is_package() {
        kbox::updater::startup();
    }
    // The log (stderr and the profile's log file; RUST_LOG changes the level) and crash reports.
    kbox::diagnostics::start();
    // A check of the desktop's notifications; it never opens or wakes the running k.box.
    if std::env::args().any(|a| a == "--test-notification") {
        std::process::exit(kbox::send_test_notification());
    }
    let platform = kbox::platform::current();
    // A command of this system that ends the process (the installer's `--register`).
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = platform.before_qt(&args) {
        std::process::exit(code);
    }
    // SAFETY: no other thread exists yet.
    unsafe {
        kbox::configure_rendering();
        kbox::platform::configure_qt(platform);
    }
    // Real mail by default; `--demo` shows the demo Accounts (never touching real data).
    let demo = std::env::args().any(|a| a == "--demo");
    // The desktop entry's Compose action, or a `mailto:` link it opens (`%u`), without D-Bus
    // activation.
    let launch = {
        use kbox_desktop::launch::Launch;
        match Launch::of_links(args.iter().map(String::as_str)) {
            Launch::Open if args.iter().any(|a| a == "--compose") => Launch::Compose,
            launch => launch,
        }
    };
    // The launcher files of this install (an AppImage, or a dev profile with its dev icon).
    platform.integrate(&kbox::service::data_home());
    // DCOM starts a second server when the running one is elevated (COM cannot cross that
    // boundary). Hand the click to the running instance and end this process.
    if args.iter().any(|a| a.eq_ignore_ascii_case("-Embedding"))
        && platform.hand_off_notification_activation()
    {
        return;
    }
    let mode = if demo {
        kbox::service::Mode::Demo
    } else {
        kbox::service::Mode::real(kbox_core::profile::home())
    };
    let instance = match &mode {
        kbox::service::Mode::Real { data, .. } => {
            match kbox::instance::Instance::acquire(data, &launch) {
                Ok(Some(primary)) => Some(primary),
                Ok(None) => return,
                Err(error) => {
                    log::error!("could not open or activate this profile: {error}");
                    std::process::exit(1);
                }
            }
        }
        kbox::service::Mode::Demo => None,
    };
    // Usage analytics (docs/adr/0026): the real profile's primary instance only.
    if instance.is_some() {
        kbox::analytics::start();
    }
    kbox::service::set_mode(mode);
    if instance.is_some() {
        platform.start_notification_activator();
    }
    kbox::agents::start();
    let qml_preview = kbox::qml_dev::requested();
    if qml_preview {
        kbox::qml_dev::enable_debugging();
    }
    // Files that Open wrote in an earlier run, before this run opens any.
    kbox::attachment_files::clear_opened_files();
    kbox::init();
    kbox::set_desktop_identity();
    let mut app = QGuiApplication::new();
    kbox::diagnostics::watch_hangs();
    kbox::memory::start();
    kbox_ui::register_fonts();
    kbox::install_wheel_debug();
    kbox::attachment_files::watch_input();
    if let Some(app) = app.as_mut() {
        kbox::set_identity(app);
    }
    let mut engine = QQmlApplicationEngine::new();
    if let Some(mut engine) = engine.as_mut() {
        if kbox::qml_dev::from_source() {
            kbox::qml_dev::load_qml_from_source(engine.as_mut());
        }
        kbox::platform_qml::qobject::kbox_app_exit_on_failed_load(engine.as_mut());
        engine.as_mut().load(&QUrl::from(MAIN_QML));
        #[cfg(unix)]
        kbox::graphics::watch(engine.as_mut());
        platform.prepare_main_window(engine.as_mut());
        if let Some(primary) = &instance {
            primary.watch(engine);
            platform.watch_notification_activations();
            platform.serve_launches();
            if launch != kbox_desktop::launch::Launch::Open {
                kbox::instance::launch("", &launch);
            }
        }
    }
    let code = kbox::exec(app, engine);
    if let Some(primary) = &instance {
        primary.stop_accepting();
        kbox::analytics::quit();
    }
    kbox::diagnostics::ended();
    #[cfg(unix)]
    if code == kbox::graphics::FAILED {
        kbox::graphics::restart_in_software();
    }
    #[cfg(feature = "updater")]
    kbox::updater::apply_on_quit();
    kbox::updates::after_quit();
    platform.ended();
    std::process::exit(code);
}
