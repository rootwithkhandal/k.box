use kbox_integrations::todoist::{
    DEFAULT_BASE_URL, NewTask, TodoistClient, TodoistError, parse_task, task_from_email,
    validate_base_url, validate_new_task,
};

#[test]
fn validates_todoist_url_and_redacts_token() {
    assert!(validate_base_url(DEFAULT_BASE_URL).is_ok());
    for bad in [
        "http://api.todoist.com",
        "https://127.0.0.1",
        "https://169.254.169.254",
        "https://user:pass@api.todoist.com",
        "https://api.todoist.com?x=1",
    ] {
        assert!(matches!(
            validate_base_url(bad),
            Err(TodoistError::InvalidBaseUrl)
        ));
    }
    let secret = "todoist_secret_token_xyz";
    let client = TodoistClient::new(DEFAULT_BASE_URL, secret).unwrap();
    let dbg = format!("{client:?}");
    assert!(!dbg.contains(secret));
    assert!(dbg.contains("<redacted>"));
}

#[test]
fn builds_validates_and_parses_email_tasks() {
    let task = task_from_email(
        "Review PR\r\n#42",
        "alex@example.com",
        Some("<msg-1@example.com>"),
        Some("tomorrow"),
        Some(4),
    );
    assert_eq!(task.content, "Review PR  #42");
    assert!(task.description.as_deref().unwrap().contains("Message-ID: <msg-1@example.com>"));
    assert!(validate_new_task(&task).is_ok());

    let bad_prio = NewTask {
        priority: Some(5),
        ..task.clone()
    };
    assert!(matches!(
        validate_new_task(&bad_prio),
        Err(TodoistError::InvalidTask(_))
    ));
    let bad_proj = NewTask {
        project_id: Some("../bad".into()),
        ..task
    };
    assert!(matches!(
        validate_new_task(&bad_proj),
        Err(TodoistError::InvalidTask(_))
    ));

    let parsed = parse_task(br#"{"id":"123","content":"Review PR","url":"https://todoist.com/showTask?id=123"}"#).unwrap();
    assert_eq!(parsed.id, "123");
}
