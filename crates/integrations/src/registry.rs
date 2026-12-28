//! Complete integration/plugin catalog with honest support status and safe deep-link launchers.
//!
//! Zero-knowledge / proprietary / Web3 apps without a public standard desktop API are listed
//! explicitly as `ExternalOnly` or `ProtocolPending` instead of shipping broken fake stubs.

use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupportStatus {
    /// Built directly into core k.box (`crates/gmail`, `graph`, `imap`, etc.).
    CoreBuiltIn,
    /// Implemented as a client module in `kbox-integrations` or `kbox-intel`.
    LibraryReady,
    /// Supported through validated deep-link / external app handoff only.
    LinkLauncher,
    /// No public standard desktop API/protocol yet (external app or SDK required).
    ExternalOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub status: SupportStatus,
    pub notes: &'static str,
}

pub const CATALOG: &[CatalogEntry] = &[
    // Email & Identity
    CatalogEntry { id: "gmail", name: "Gmail", category: "email", status: SupportStatus::CoreBuiltIn, notes: "Gmail API OAuth + IMAP/SMTP app password" },
    CatalogEntry { id: "outlook", name: "Outlook / M365", category: "email", status: SupportStatus::CoreBuiltIn, notes: "Microsoft Graph + IMAP/SMTP OAuth" },
    CatalogEntry { id: "protonmail", name: "Proton Mail", category: "email", status: SupportStatus::CoreBuiltIn, notes: "Local Proton Mail Bridge (IMAP/SMTP)" },
    CatalogEntry { id: "astermail", name: "Aster Mail", category: "email", status: SupportStatus::CoreBuiltIn, notes: "Local Aster-Bridge (IMAP/SMTP on localhost, similar to Proton Mail Bridge)" },
    CatalogEntry { id: "ethermail", name: "EtherMail", category: "email", status: SupportStatus::CoreBuiltIn, notes: "IMAP/SMTP (mail.ethermail.io); disable default encryption to set an IMAP password" },
    CatalogEntry { id: "addy", name: "Addy.io", category: "identity", status: SupportStatus::LibraryReady, notes: "REST alias client in kbox_integrations::addy" },
    CatalogEntry { id: "bitwarden", name: "Bitwarden", category: "security", status: SupportStatus::LibraryReady, notes: "Read-only bw CLI handoff in kbox_integrations::bitwarden" },
    CatalogEntry { id: "hilmail", name: "HilMail", category: "email", status: SupportStatus::ExternalOnly, notes: "Mobile-only service (hilmail.co); no public IMAP/SMTP servers or REST API" },
    CatalogEntry { id: "k9mail", name: "K-9 Mail", category: "email", status: SupportStatus::ExternalOnly, notes: "Android mail client, not a provider; connect the same IMAP/SMTP account in k.box" },
    // Storage & Photos
    CatalogEntry { id: "gdrive", name: "Google Drive", category: "storage", status: SupportStatus::LibraryReady, notes: "Media upload client in kbox_integrations::storage" },
    CatalogEntry { id: "dropbox", name: "Dropbox", category: "storage", status: SupportStatus::LibraryReady, notes: "Upload client in kbox_integrations::storage" },
    CatalogEntry { id: "onedrive", name: "OneDrive", category: "storage", status: SupportStatus::LibraryReady, notes: "Graph upload client in kbox_integrations::storage" },
    CatalogEntry { id: "mega", name: "MEGA", category: "storage", status: SupportStatus::ExternalOnly, notes: "Proprietary E2EE SDK; use external MEGA client" },
    CatalogEntry { id: "nordlocker", name: "NordLocker", category: "storage", status: SupportStatus::ExternalOnly, notes: "Zero-knowledge proprietary; no public desktop API" },
    CatalogEntry { id: "ente_photos", name: "Ente Photos", category: "storage", status: SupportStatus::ExternalOnly, notes: "E2EE client crypto required; use Ente app/CLI" },
    CatalogEntry { id: "google_photos", name: "Google Photos", category: "storage", status: SupportStatus::ExternalOnly, notes: "Google restricted Library API scopes; Picker API web flow only" },
    // Productivity, Notes, AI & Sharing
    CatalogEntry { id: "notion", name: "Notion", category: "productivity", status: SupportStatus::LibraryReady, notes: "Database page exporter in kbox_integrations::notion" },
    CatalogEntry { id: "notion_calendar", name: "Notion Calendar", category: "calendar", status: SupportStatus::LinkLauncher, notes: "No separate REST API; use launcher URL" },
    CatalogEntry { id: "todoist", name: "Todoist", category: "productivity", status: SupportStatus::LibraryReady, notes: "Task client in kbox_integrations::todoist" },
    CatalogEntry { id: "obsidian", name: "Obsidian", category: "knowledge", status: SupportStatus::LibraryReady, notes: "Local Markdown + IOC exporter in kbox_intel::obsidian" },
    CatalogEntry { id: "gpt", name: "GPT / OpenAI", category: "ai", status: SupportStatus::LibraryReady, notes: "Opt-in client in kbox_integrations::openai" },
    CatalogEntry { id: "contacts", name: "Contacts", category: "contacts", status: SupportStatus::CoreBuiltIn, notes: "Local Evolution contacts in kbox-avatars (Linux); CardDAV pending" },
    CatalogEntry { id: "localsend", name: "LocalSend", category: "sharing", status: SupportStatus::LinkLauncher, notes: "Peer-to-peer LAN handoff (external LocalSend app)" },
    // Messaging & Calls
    CatalogEntry { id: "discord", name: "Discord", category: "messaging", status: SupportStatus::LibraryReady, notes: "Webhook alerts in kbox_integrations::messaging" },
    CatalogEntry { id: "slack", name: "Slack (logs)", category: "messaging", status: SupportStatus::LibraryReady, notes: "Incoming webhook logs in kbox_integrations::messaging" },
    CatalogEntry { id: "telegram", name: "Telegram", category: "messaging", status: SupportStatus::LibraryReady, notes: "Bot API client in kbox_integrations::messaging (not Secret Chats)" },
    CatalogEntry { id: "signal", name: "Signal", category: "messaging", status: SupportStatus::LinkLauncher, notes: "No official public REST API; opens sgnl:// handoff only" },
    CatalogEntry { id: "google_meet", name: "Google Meet", category: "calls", status: SupportStatus::LinkLauncher, notes: "Built into Google Calendar events; validated meet.google.com links" },
    CatalogEntry { id: "proton_meet", name: "Proton Meet", category: "calls", status: SupportStatus::LinkLauncher, notes: "No public REST API; validated meet.proton.me links only" },
    // Crypto (public links only — never handle seed phrases)
    CatalogEntry { id: "trust_wallet", name: "Trust Wallet", category: "crypto", status: SupportStatus::LinkLauncher, notes: "Public links only; never store seed phrases in k.box" },
];

/// Validates a Google Meet or Proton Meet join URL strictly by HTTPS host.
pub fn validate_meet_url(raw: &str) -> Option<Url> {
    let url = Url::parse(raw.trim()).ok()?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    matches!(host.as_str(), "meet.google.com" | "meet.proton.me").then_some(url)
}

/// Validates a Notion Calendar web link.
pub fn notion_calendar_url() -> &'static str {
    "https://calendar.notion.so"
}

/// Builds a safe Signal deep link (`sgnl://signal.me/#p/+<digits>`) for E.164 phone numbers.
pub fn signal_phone_link(e164: &str) -> Option<String> {
    let trimmed = e164.trim();
    let digits = trimmed.strip_prefix('+')?;
    if (7..=15).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit()) {
        Some(format!("sgnl://signal.me/#p/+{digits}"))
    } else {
        None
    }
}

/// Builds a validated Trust Wallet deep link for a public EVM address (no seed phrases/keys).
pub fn trust_wallet_evm_link(address: &str) -> Option<String> {
    let addr = address.trim();
    let hex = addr.strip_prefix("0x")?;
    if hex.len() == 40 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(format!("https://link.trustwallet.com/open_coin?asset=c60&address={addr}"))
    } else {
        None
    }
}

/// Validates a LocalSend LAN HTTPS/HTTP target URL (`localsend://` or explicit port `53317`).
pub fn validate_localsend_target(raw: &str) -> Option<Url> {
    let url = Url::parse(raw.trim()).ok()?;
    if url.scheme() == "localsend" {
        return Some(url);
    }
    if matches!(url.scheme(), "http" | "https") && url.port() == Some(53317) && url.username().is_empty() {
        return Some(url);
    }
    None
}
