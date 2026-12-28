//! The k.box UI QML module, `KBox.Ui`: the generated `Theme` singleton and the components.
//! `qml/Theme.qml` and `qml/shadows/` are generated: run `cargo run -p kbox-tokens --bin kbox-gen-theme`.

mod fonts;
mod keymap;

/// Adds the bundled Geist fonts (`fonts/`) to Qt's font database, so `Theme` finds them. Call
/// once, after the QGuiApplication exists and before a QML engine loads anything.
pub fn register_fonts() {
    fonts::ffi::kbox_register_fonts();
}

/// Registers `KBox.Ui` with Qt. Call once, before a QML engine loads anything.
pub fn init() {
    cxx_qt::init_crate!(kbox_ui);
    cxx_qt::init_qml_module!("KBox.Ui");
}
