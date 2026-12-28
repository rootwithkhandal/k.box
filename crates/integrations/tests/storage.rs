use kbox_integrations::storage::{
    CloudStorageClient, StorageError, dropbox_api_arg, onedrive_upload_url, sanitize_segment,
};

#[test]
fn sanitizes_storage_paths_and_redacts_token() {
    assert_eq!(sanitize_segment("../../invoice:1.pdf").unwrap(), "invoice_1.pdf");
    assert!(matches!(sanitize_segment("..."), Err(StorageError::InvalidPath)));

    let arg = dropbox_api_arg("kbox-archive", "../file.pdf").unwrap();
    assert!(arg.contains("/kbox-archive/file.pdf"));

    let url = onedrive_upload_url("kbox", "doc.pdf").unwrap();
    assert_eq!(
        url.as_str(),
        "https://graph.microsoft.com/v1.0/me/drive/root:/kbox/doc.pdf:/content"
    );

    let secret = "oauth_secret_token_789";
    let dbg = format!("{:?}", CloudStorageClient::new(secret).unwrap());
    assert!(!dbg.contains(secret));
    assert!(dbg.contains("<redacted>"));
}
