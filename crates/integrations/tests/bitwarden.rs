use kbox_integrations::bitwarden::{
    BitwardenError, build_password_command, validate_item_id, validate_session,
};

#[test]
fn rejects_flag_and_shell_injection_in_item_ids() {
    assert_eq!(
        validate_item_id("550e8400-e29b-41d4-a716-446655440000").unwrap(),
        "550e8400-e29b-41d4-a716-446655440000"
    );
    for bad in ["", "--output=file", "-f", "id;whoami", "id$(x)", "has space", "a/b"] {
        assert!(
            matches!(validate_item_id(bad), Err(BitwardenError::InvalidItem)),
            "should reject {bad}"
        );
    }
    assert!(matches!(
        validate_session("bad session"),
        Err(BitwardenError::InvalidSession)
    ));
}

#[test]
fn passes_session_only_via_env_never_argv() {
    let session = "session_secret_abc";
    let cmd = build_password_command("item-123", session).unwrap();
    let args: Vec<_> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
    assert!(!args.iter().any(|a| a.contains(session)));
    assert_eq!(args, ["get", "password", "--nointeraction", "--", "item-123"]);
    let envs: Vec<_> = cmd
        .get_envs()
        .filter_map(|(k, v)| Some((k.to_string_lossy().into_owned(), v?.to_string_lossy().into_owned())))
        .collect();
    assert!(envs.contains(&("BW_SESSION".to_owned(), session.to_owned())));
}
