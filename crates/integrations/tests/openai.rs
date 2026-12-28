use kbox_integrations::openai::{
    DEFAULT_BASE_URL, OpenAiClient, OpenAiError, build_chat_payload, parse_chat_reply,
    validate_base_url,
};

#[test]
fn validates_openai_inputs_parses_reply_and_redacts_key() {
    assert!(validate_base_url(DEFAULT_BASE_URL).is_ok());
    assert!(matches!(
        validate_base_url("http://api.openai.com"),
        Err(OpenAiError::InvalidBaseUrl)
    ));
    let payload = build_chat_payload("gpt-4o-mini", "Summarize", "hello").unwrap();
    assert_eq!(payload["model"], "gpt-4o-mini");
    assert!(build_chat_payload("bad model!", "sys", "hi").is_err());

    let reply = parse_chat_reply(br#"{"choices":[{"message":{"content":"Summary text"}}]}"#).unwrap();
    assert_eq!(reply, "Summary text");

    let key = "sk-secret-key-xyz";
    let dbg = format!("{:?}", OpenAiClient::new(DEFAULT_BASE_URL, key).unwrap());
    assert!(!dbg.contains(key));
    assert!(dbg.contains("<redacted>"));
}
