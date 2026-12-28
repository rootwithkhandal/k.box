use kbox_integrations::registry::{
    CATALOG, signal_phone_link, trust_wallet_evm_link, validate_localsend_target,
    validate_meet_url,
};

#[test]
fn catalog_covers_requested_services_and_validates_links() {
    for id in [
        "addy", "bitwarden", "discord", "gdrive", "dropbox", "mega", "gpt", "contacts",
        "protonmail", "notion", "notion_calendar", "todoist", "localsend", "slack",
        "trust_wallet", "nordlocker", "onedrive", "ente_photos", "google_photos",
        "gmail", "outlook", "hilmail", "ethermail", "signal", "telegram",
        "google_meet", "proton_meet",
    ] {
        assert!(CATALOG.iter().any(|e| e.id == id), "missing catalog entry: {id}");
    }

    assert!(validate_meet_url("https://meet.google.com/abc-defg-hij").is_some());
    assert!(validate_meet_url("https://meet.proton.me/join/id=1").is_some());
    assert!(validate_meet_url("https://evil.example/meet").is_none());

    assert_eq!(
        signal_phone_link("+15551234567").as_deref(),
        Some("sgnl://signal.me/#p/+15551234567")
    );
    assert!(signal_phone_link("15551234567").is_none());

    assert!(trust_wallet_evm_link("0x000000000000000000000000000000000000dead").is_some());
    assert!(trust_wallet_evm_link("seed phrase words").is_none());

    assert!(validate_localsend_target("http://192.168.1.20:53317/").is_some());
    assert!(validate_localsend_target("http://192.168.1.20:8080/").is_none());
}
