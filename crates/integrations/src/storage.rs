//! Opt-in cloud storage upload helpers: Dropbox, OneDrive (Graph), and Google Drive.
//!
//! All uploads require an explicit OAuth bearer token (wrapped in [`zeroize::Zeroizing`]),
//! enforce HTTPS + `PublicResolver`, cap upload size, and sanitize remote filenames.

use std::sync::Arc;
use std::time::Duration;

use kbox_net::public_http::{PublicResolver, allowed_hop, read_bounded};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};
use reqwest::{Client, StatusCode};
use serde_json::json;
use thiserror::Error;
use url::Url;
use zeroize::Zeroizing;

pub const DROPBOX_UPLOAD_URL: &str = "https://content.dropboxapi.com/2/files/upload";
pub const ONEDRIVE_BASE_URL: &str = "https://graph.microsoft.com";
pub const GDRIVE_UPLOAD_URL: &str = "https://www.googleapis.com/upload/drive/v3/files?uploadType=media";

const MAX_UPLOAD_BYTES: usize = 25 * 1024 * 1024;
const MAX_RESPONSE_BYTES: usize = 256 * 1024;
const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("access token is empty or contains invalid characters")]
    InvalidToken,
    #[error("invalid remote path or filename")]
    InvalidPath,
    #[error("file exceeds {MAX_UPLOAD_BYTES} bytes upload cap")]
    FileTooLarge,
    #[error("storage provider refused credentials")]
    Unauthorized,
    #[error("storage provider rate limit reached")]
    RateLimited,
    #[error("storage provider answered HTTP {0}")]
    Http(u16),
    #[error("could not reach storage provider")]
    Network,
}

/// Sanitizes a single remote file/folder segment (blocks traversal and control chars).
pub fn sanitize_segment(raw: &str) -> Result<String, StorageError> {
    let last = raw.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = last
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_start_matches('.').trim_end_matches(['.', ' ']);
    if trimmed.is_empty() || trimmed == ".." || trimmed.len() > 200 {
        return Err(StorageError::InvalidPath);
    }
    Ok(trimmed.to_owned())
}

pub fn dropbox_api_arg(folder: &str, name: &str) -> Result<String, StorageError> {
    let seg_folder = sanitize_segment(folder)?;
    let seg_name = sanitize_segment(name)?;
    Ok(json!({
        "path": format!("/{seg_folder}/{seg_name}"),
        "mode": "add",
        "autorename": true,
        "mute": true,
    })
    .to_string())
}

pub fn onedrive_upload_url(folder: &str, name: &str) -> Result<Url, StorageError> {
    let seg_folder = sanitize_segment(folder)?;
    let seg_name = sanitize_segment(name)?;
    let mut url = Url::parse(ONEDRIVE_BASE_URL).map_err(|_| StorageError::Network)?;
    {
        let mut path = url.path_segments_mut().map_err(|_| StorageError::Network)?;
        path.extend(["v1.0", "me", "drive", "root:"]);
        path.push(&seg_folder);
        path.push(&format!("{seg_name}:"));
        path.push("content");
    }
    if !allowed_hop(&url) {
        return Err(StorageError::InvalidPath);
    }
    Ok(url)
}

pub struct CloudStorageClient {
    token: Zeroizing<String>,
    http: Client,
}

impl std::fmt::Debug for CloudStorageClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CloudStorageClient")
            .field("token", &"<redacted>")
            .finish()
    }
}

impl CloudStorageClient {
    pub fn new(access_token: impl Into<String>) -> Result<Self, StorageError> {
        let token = Zeroizing::new(access_token.into().trim().to_owned());
        if token.is_empty() || token.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(StorageError::InvalidToken);
        }
        let http = Client::builder()
            .dns_resolver(Arc::new(PublicResolver))
            .redirect(reqwest::redirect::Policy::none())
            .https_only(true)
            .no_proxy()
            .timeout(TIMEOUT)
            .user_agent("kbox-integrations/storage")
            .build()
            .map_err(|_| StorageError::Network)?;
        Ok(Self { token, http })
    }

    async fn finish(&self, res: reqwest::Response) -> Result<Vec<u8>, StorageError> {
        match res.status() {
            s if s.is_success() => read_bounded(res, MAX_RESPONSE_BYTES)
                .await
                .ok_or(StorageError::Network),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(StorageError::Unauthorized),
            StatusCode::TOO_MANY_REQUESTS => Err(StorageError::RateLimited),
            other => Err(StorageError::Http(other.as_u16())),
        }
    }

    pub async fn upload_dropbox(
        &self,
        folder: &str,
        name: &str,
        bytes: Vec<u8>,
    ) -> Result<Vec<u8>, StorageError> {
        if bytes.len() > MAX_UPLOAD_BYTES {
            return Err(StorageError::FileTooLarge);
        }
        let arg = dropbox_api_arg(folder, name)?;
        let res = self
            .http
            .post(DROPBOX_UPLOAD_URL)
            .header(AUTHORIZATION, format!("Bearer {}", self.token.as_str()))
            .header("Dropbox-API-Arg", arg)
            .header(CONTENT_TYPE, "application/octet-stream")
            .body(bytes)
            .send()
            .await
            .map_err(|_| StorageError::Network)?;
        self.finish(res).await
    }

    pub async fn upload_onedrive(
        &self,
        folder: &str,
        name: &str,
        mime: &str,
        bytes: Vec<u8>,
    ) -> Result<Vec<u8>, StorageError> {
        if bytes.len() > MAX_UPLOAD_BYTES {
            return Err(StorageError::FileTooLarge);
        }
        let url = onedrive_upload_url(folder, name)?;
        let res = self
            .http
            .put(url)
            .header(AUTHORIZATION, format!("Bearer {}", self.token.as_str()))
            .header(CONTENT_TYPE, mime)
            .body(bytes)
            .send()
            .await
            .map_err(|_| StorageError::Network)?;
        self.finish(res).await
    }

    pub async fn upload_gdrive_media(
        &self,
        mime: &str,
        bytes: Vec<u8>,
    ) -> Result<Vec<u8>, StorageError> {
        if bytes.len() > MAX_UPLOAD_BYTES {
            return Err(StorageError::FileTooLarge);
        }
        let res = self
            .http
            .post(GDRIVE_UPLOAD_URL)
            .header(AUTHORIZATION, format!("Bearer {}", self.token.as_str()))
            .header(CONTENT_TYPE, mime)
            .body(bytes)
            .send()
            .await
            .map_err(|_| StorageError::Network)?;
        self.finish(res).await
    }
}
