//! `Integrations`, the QML singleton for Settings › Integrations.
//!
//! Exposes `kbox_integrations::registry::CATALOG` honestly by support status, stores non-secret
//! enable flags in `QtCore.Settings` on the QML side, and keeps API tokens/keys/webhook URLs
//! strictly in the OS keyring via `kbox_auth::SystemSecrets`. Secret values are never returned to
//! QML; only a boolean map of which integrations have a saved secret is exposed.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// Static catalog serialized from `kbox_integrations::registry::CATALOG`.
        #[qproperty(QString, catalog_json, READ, CONSTANT, cxx_name = "catalogJson")]
        /// JSON object `{ "<id>": true }` indicating which integrations have a secret saved in
        /// the OS keyring. Never contains secret values.
        #[qproperty(QString, saved_keys_json, READ, NOTIFY, cxx_name = "savedKeysJson")]
        /// True while an OS keyring read/write/delete runs.
        #[qproperty(bool, busy, READ, NOTIFY)]
        type Integrations = super::IntegrationsRust;

        /// Checks the OS keyring for saved secrets on a worker thread.
        #[qinvokable]
        #[cxx_name = "refreshKeys"]
        fn refresh_keys(self: Pin<&mut Integrations>);

        /// Saves an API token, key, or webhook URL in the OS keyring. Never writes plaintext.
        #[qinvokable]
        #[cxx_name = "saveSecret"]
        fn save_secret(self: Pin<&mut Integrations>, id: &QString, secret: &QString);

        /// Deletes an integration secret from the OS keyring.
        #[qinvokable]
        #[cxx_name = "clearSecret"]
        fn clear_secret(self: Pin<&mut Integrations>, id: &QString);

        /// Validates a deep link or join URL in Rust before QML opens it externally.
        /// Returns the normalized URL string, or "" when invalid.
        #[qinvokable]
        #[cxx_name = "validateLink"]
        fn validate_link(&self, id: &QString, raw: &QString) -> QString;

        /// Emitted when a save or remove finishes.
        #[qsignal]
        #[cxx_name = "secretResult"]
        fn secret_result(self: Pin<&mut Integrations>, id: QString, ok: bool, message: QString);
    }

    impl cxx_qt::Threading for Integrations {}
}

use std::collections::BTreeMap;
use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use kbox_auth::SystemSecrets;
use kbox_integrations::registry::{
    CATALOG, CatalogEntry, SupportStatus, notion_calendar_url, signal_phone_link,
    trust_wallet_evm_link, validate_localsend_target, validate_meet_url,
};
use serde_json::json;
use zeroize::Zeroizing;

pub struct IntegrationsRust {
    catalog_json: QString,
    saved_keys_json: QString,
    busy: bool,
}

impl Default for IntegrationsRust {
    fn default() -> Self {
        Self {
            catalog_json: QString::from(build_catalog_json().as_str()),
            saved_keys_json: QString::from("{}"),
            busy: false,
        }
    }
}

fn secret_spec(id: &str) -> Option<(&'static str, &'static str)> {
    match id {
        "addy" => Some(("API token", "Paste your Addy.io API token")),
        "gdrive" => Some(("Access token", "Paste your Google Drive OAuth access token")),
        "dropbox" => Some(("Access token", "Paste your Dropbox access token")),
        "onedrive" => Some(("Access token", "Paste your Microsoft Graph access token")),
        "notion" => Some(("Integration token", "Paste your Notion internal integration token")),
        "todoist" => Some(("API token", "Paste your Todoist API token")),
        "gpt" => Some(("API key", "Paste your OpenAI API key")),
        "discord" => Some(("Webhook URL", "Paste your Discord webhook URL")),
        "slack" => Some(("Webhook URL", "Paste your Slack incoming webhook URL")),
        "telegram" => Some(("Bot token", "Paste your Telegram bot token")),
        _ => None,
    }
}

fn static_launch_url(id: &str) -> &'static str {
    match id {
        "notion_calendar" => notion_calendar_url(),
        "google_meet" => "https://meet.google.com",
        "proton_meet" => "https://meet.proton.me",
        _ => "",
    }
}

fn link_prompt(id: &str) -> &'static str {
    match id {
        "signal" => "Phone number in E.164 format, for example +15550100",
        "localsend" => "LocalSend link, for example localsend:// or http://192.168.1.10:53317",
        "google_meet" => "Meeting link on meet.google.com",
        "proton_meet" => "Meeting link on meet.proton.me",
        "trust_wallet" => "Public EVM address starting with 0x (never a seed phrase)",
        _ => "",
    }
}

fn status_key(status: SupportStatus) -> &'static str {
    match status {
        SupportStatus::CoreBuiltIn => "built_in",
        SupportStatus::LibraryReady => "ready",
        SupportStatus::LinkLauncher => "link",
        SupportStatus::ExternalOnly => "external",
    }
}

fn entry_json(entry: &CatalogEntry) -> serde_json::Value {
    let secret = secret_spec(entry.id);
    let uses_account_flow = matches!(
        entry.id,
        "gmail" | "outlook" | "protonmail" | "astermail" | "ethermail"
    );
    let needs_vault_path = entry.id == "obsidian";
    json!({
        "id": entry.id,
        "name": entry.name,
        "category": entry.category,
        "status": status_key(entry.status),
        "notes": entry.notes,
        "secretLabel": secret.map_or("", |(label, _)| label),
        "secretHint": secret.map_or("", |(_, hint)| hint),
        "launchUrl": static_launch_url(entry.id),
        "linkPrompt": link_prompt(entry.id),
        "usesAccountFlow": uses_account_flow,
        "needsVaultPath": needs_vault_path,
    })
}

fn build_catalog_json() -> String {
    let items: Vec<serde_json::Value> = CATALOG.iter().map(entry_json).collect();
    serde_json::to_string(&items).unwrap_or_else(|_| "[]".to_owned())
}

fn is_token_integration(id: &str) -> bool {
    CATALOG.iter().any(|entry| entry.id == id) && secret_spec(id).is_some()
}

fn run_blocking<T>(future: impl std::future::Future<Output = kbox_core::contract::Result<T>>) -> kbox_core::contract::Result<T> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| kbox_core::contract::Error::Storage(format!("could not start keyring worker: {e}")))?;
    runtime.block_on(future)
}

fn saved_keys_snapshot(secrets: &SystemSecrets) -> impl std::future::Future<Output = BTreeMap<String, bool>> + '_ {
    async move {
        let mut map = BTreeMap::new();
        for entry in CATALOG {
            if secret_spec(entry.id).is_some()
                && matches!(secrets.load_integration_secret(entry.id).await, Ok(Some(val)) if !val.is_empty())
            {
                map.insert(entry.id.to_owned(), true);
            }
        }
        map
    }
}

impl qobject::Integrations {
    fn set_busy_flag(mut self: Pin<&mut Self>, busy: bool) {
        if self.busy == busy {
            return;
        }
        self.as_mut().rust_mut().busy = busy;
        self.as_mut().busy_changed();
    }

    fn set_saved_keys_map(mut self: Pin<&mut Self>, map: &BTreeMap<String, bool>) {
        let json = serde_json::to_string(map).unwrap_or_else(|_| "{}".to_owned());
        self.as_mut().rust_mut().saved_keys_json = QString::from(json.as_str());
        self.as_mut().saved_keys_json_changed();
    }

    pub fn refresh_keys(mut self: Pin<&mut Self>) {
        if self.busy {
            return;
        }
        self.as_mut().set_busy_flag(true);
        let qt_thread = self.qt_thread();
        std::thread::spawn(move || {
            let map = run_blocking(async {
                let secrets = SystemSecrets::connect().await?;
                Ok(saved_keys_snapshot(&secrets).await)
            })
            .unwrap_or_default();
            let _ = qt_thread.queue(move |mut obj| {
                obj.as_mut().set_saved_keys_map(&map);
                obj.as_mut().set_busy_flag(false);
            });
        });
    }

    pub fn save_secret(mut self: Pin<&mut Self>, id: &QString, secret: &QString) {
        let id = id.to_string();
        if !is_token_integration(&id) {
            self.as_mut().secret_result(
                QString::from(id.as_str()),
                false,
                QString::from("This integration does not accept a saved secret."),
            );
            return;
        }
        let secret = Zeroizing::new(secret.to_string().trim().to_owned());
        if secret.is_empty() {
            self.as_mut().secret_result(
                QString::from(id.as_str()),
                false,
                QString::from("Enter a value before saving."),
            );
            return;
        }
        const MAX_SECRET_BYTES: usize = 4096;
        if secret.len() > MAX_SECRET_BYTES {
            self.as_mut().secret_result(
                QString::from(id.as_str()),
                false,
                QString::from("This secret is too long to save."),
            );
            return;
        }
        if self.busy {
            return;
        }
        self.as_mut().set_busy_flag(true);
        let qt_thread = self.qt_thread();
        std::thread::spawn(move || {
            let result = run_blocking(async {
                let secrets = SystemSecrets::connect().await?;
                secrets.store_integration_secret(&id, &secret).await?;
                Ok(saved_keys_snapshot(&secrets).await)
            });
            drop(secret);
            let _ = qt_thread.queue(move |mut obj| {
                obj.as_mut().set_busy_flag(false);
                match result {
                    Ok(map) => {
                        obj.as_mut().set_saved_keys_map(&map);
                        obj.as_mut().secret_result(
                            QString::from(id.as_str()),
                            true,
                            QString::from("Saved in your system keyring."),
                        );
                    }
                    Err(err) => {
                        obj.as_mut().secret_result(
                            QString::from(id.as_str()),
                            false,
                            QString::from(err.to_string().as_str()),
                        );
                    }
                }
            });
        });
    }

    pub fn clear_secret(mut self: Pin<&mut Self>, id: &QString) {
        let id = id.to_string();
        if !is_token_integration(&id) || self.busy {
            return;
        }
        self.as_mut().set_busy_flag(true);
        let qt_thread = self.qt_thread();
        std::thread::spawn(move || {
            let result = run_blocking(async {
                let secrets = SystemSecrets::connect().await?;
                secrets.delete_integration_secret(&id).await?;
                Ok(saved_keys_snapshot(&secrets).await)
            });
            let _ = qt_thread.queue(move |mut obj| {
                obj.as_mut().set_busy_flag(false);
                match result {
                    Ok(map) => {
                        obj.as_mut().set_saved_keys_map(&map);
                        obj.as_mut().secret_result(
                            QString::from(id.as_str()),
                            true,
                            QString::from("Removed from your system keyring."),
                        );
                    }
                    Err(err) => {
                        obj.as_mut().secret_result(
                            QString::from(id.as_str()),
                            false,
                            QString::from(err.to_string().as_str()),
                        );
                    }
                }
            });
        });
    }

    pub fn validate_link(&self, id: &QString, raw: &QString) -> QString {
        let id = id.to_string();
        let raw = raw.to_string();
        let valid = match id.as_str() {
            "notion_calendar" => Some(notion_calendar_url().to_owned()),
            "google_meet" | "proton_meet" => validate_meet_url(&raw).map(|u| u.to_string()),
            "signal" => signal_phone_link(&raw),
            "trust_wallet" => trust_wallet_evm_link(&raw),
            "localsend" => validate_localsend_target(&raw).map(|u| u.to_string()),
            _ => None,
        };
        QString::from(valid.as_deref().unwrap_or(""))
    }
}
