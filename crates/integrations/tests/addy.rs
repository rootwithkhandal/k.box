use kbox_integrations::addy::{
    AddyClient, AddyError, AliasFormat, DEFAULT_BASE_URL, NewAlias, parse_alias, parse_alias_list,
    validate_alias_id, validate_base_url, validate_new_alias,
};

#[test]
fn validates_base_url_and_blocks_ssrf_targets() {
    assert!(validate_base_url(DEFAULT_BASE_URL).is_ok());
    for bad in [
        "http://app.addy.io",
        "https://127.0.0.1",
        "https://169.254.169.254",
        "https://10.0.0.1",
        "https://user:pass@app.addy.io",
        "https://app.addy.io?x=1",
        "https://app.addy.io#frag",
    ] {
        assert!(
            matches!(validate_base_url(bad), Err(AddyError::InvalidBaseUrl)),
            "should reject {bad}"
        );
    }
}

#[test]
fn validates_alias_ids_and_redacts_token_in_debug() {
    assert_eq!(validate_alias_id("a1b2c3-d4_e5").unwrap(), "a1b2c3-d4_e5");
    for bad in ["", "../users", "a/b", "id?x=1", "has space"] {
        assert!(matches!(
            validate_alias_id(bad),
            Err(AddyError::InvalidAliasId)
        ));
    }

    let secret = "addy_super_secret_token_123";
    let client = AddyClient::new(DEFAULT_BASE_URL, secret).unwrap();
    let dbg = format!("{client:?}");
    assert!(!dbg.contains(secret));
    assert!(dbg.contains("<redacted>"));
}

#[test]
fn parses_list_and_single_alias_envelopes_and_validates_new_alias() {
    let list_json = br#"{"data":[{"id":"id-1","email":"a@anonaddy.me","description":"work","active":true,"emails_forwarded":3,"emails_blocked":1}]}"#;
    let aliases = parse_alias_list(list_json).unwrap();
    assert_eq!(aliases.len(), 1);
    assert_eq!(aliases[0].email, "a@anonaddy.me");
    assert!(aliases[0].active);

    let single_json = br#"{"data":{"id":"id-2","email":"b@anonaddy.me","active":false}}"#;
    let alias = parse_alias(single_json).unwrap();
    assert_eq!(alias.id, "id-2");
    assert!(!alias.active);

    let bad_custom = NewAlias {
        domain: "anonaddy.me".into(),
        description: Some("custom".into()),
        format: Some(AliasFormat::Custom),
        local_part: None,
    };
    assert!(matches!(
        validate_new_alias(&bad_custom),
        Err(AddyError::InvalidRequest(_))
    ));
}
