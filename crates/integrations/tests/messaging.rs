use kbox_integrations::messaging::{
    MessagingError, TelegramClient, validate_discord_webhook, validate_slack_webhook,
    validate_telegram_chat_id, validate_telegram_token,
};

#[test]
fn validates_discord_slack_and_telegram_inputs() {
    assert!(validate_discord_webhook("https://discord.com/api/webhooks/123/abc").is_ok());
    assert!(matches!(
        validate_discord_webhook("https://evil.example/api/webhooks/123/abc"),
        Err(MessagingError::InvalidUrl)
    ));
    assert!(validate_slack_webhook("https://hooks.slack.com/services/T1/B1/X1").is_ok());
    assert!(matches!(
        validate_slack_webhook("http://hooks.slack.com/services/T1/B1/X1"),
        Err(MessagingError::InvalidUrl)
    ));

    let token = "123456:ABCDEF_ghijkl-1234567890";
    assert!(validate_telegram_token(token).is_ok());
    assert!(matches!(
        validate_telegram_token("badtoken"),
        Err(MessagingError::InvalidInput(_))
    ));
    assert_eq!(validate_telegram_chat_id("-100123456789").unwrap(), "-100123456789");
    assert_eq!(validate_telegram_chat_id("@mychannel").unwrap(), "@mychannel");
    assert!(validate_telegram_chat_id("bad chat").is_err());

    let dbg = format!("{:?}", TelegramClient::new(token).unwrap());
    assert!(!dbg.contains(token));
    assert!(dbg.contains("<redacted>"));
}
