use kbox_integrations::notion::{
    DEFAULT_BASE_URL, EmailNote, NotionClient, NotionError, build_page_payload,
    parse_created_page, validate_base_url, validate_database_id,
};

#[test]
fn validates_notion_url_db_id_and_redacts_token() {
    assert!(validate_base_url(DEFAULT_BASE_URL).is_ok());
    assert!(matches!(
        validate_base_url("http://api.notion.com"),
        Err(NotionError::InvalidBaseUrl)
    ));
    assert!(matches!(
        validate_base_url("https://127.0.0.1"),
        Err(NotionError::InvalidBaseUrl)
    ));
    assert_eq!(
        validate_database_id("12345678-1234-1234-1234-123456789abc").unwrap(),
        "12345678-1234-1234-1234-123456789abc"
    );
    assert!(matches!(
        validate_database_id("../pages"),
        Err(NotionError::InvalidInput(_))
    ));
    let secret = "ntn_secret_token_abc";
    let dbg = format!("{:?}", NotionClient::new(DEFAULT_BASE_URL, secret).unwrap());
    assert!(!dbg.contains(secret));
    assert!(dbg.contains("<redacted>"));
}

#[test]
fn builds_clamped_page_payload_and_parses_response() {
    let note = EmailNote {
        database_id: "12345678-1234-1234-1234-123456789abc".into(),
        title_property: "Name".into(),
        title: "Research\r\nNote".into(),
        from: "alice@example.com".into(),
        message_id: Some("<r-1@example.com>".into()),
        summary: "a".repeat(5_000),
    };
    let payload = build_page_payload(&note).unwrap();
    assert_eq!(
        payload["properties"]["Name"]["title"][0]["text"]["content"],
        "Research  Note"
    );
    let block = payload["children"][1]["code"]["rich_text"][0]["text"]["content"]
        .as_str()
        .unwrap();
    assert_eq!(block.len(), 1_900);

    let created = parse_created_page(br#"{"id":"pg-1","url":"https://notion.so/pg-1"}"#).unwrap();
    assert_eq!(created.id, "pg-1");
}
