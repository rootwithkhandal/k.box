use kbox_integrations::webhooks::{
    WebhookClient, WebhookError, build_ntfy_url, validate_ntfy_topic, validate_webhook_url,
};

#[test]
fn validates_webhook_urls_topics_and_redacts_token() {
    assert!(validate_webhook_url("https://ntfy.example.com").is_ok());
    for bad in [
        "http://ntfy.example.com",
        "https://127.0.0.1/hook",
        "https://169.254.169.254/latest",
        "https://user:pass@n8n.example.com/hook",
        "https://n8n.example.com/hook#frag",
    ] {
        assert!(
            matches!(validate_webhook_url(bad), Err(WebhookError::InvalidUrl)),
            "should block {bad}"
        );
    }

    assert_eq!(validate_ntfy_topic("kbox_alerts-1").unwrap(), "kbox_alerts-1");
    for bad in ["", "../admin", "a/b", "bad topic", "a?b=c"] {
        assert!(matches!(
            validate_ntfy_topic(bad),
            Err(WebhookError::InvalidInput)
        ));
    }

    let url = build_ntfy_url("https://ntfy.example.com", "kbox_alerts").unwrap();
    assert_eq!(url.as_str(), "https://ntfy.example.com/kbox_alerts");

    let secret = "tk_ntfy_secret_123";
    let dbg = format!("{:?}", WebhookClient::new(Some(secret.into())).unwrap());
    assert!(!dbg.contains(secret));
    assert!(dbg.contains("<redacted>"));
}
