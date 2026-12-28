//! Todoist email-to-task REST client (opt-in, DNS-pinned HTTPS, redacted token).

use std::sync::Arc;
use std::time::Duration;

use kbox_net::public_http::{PublicResolver, allowed_hop, read_bounded};
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;
use zeroize::Zeroizing;

pub const DEFAULT_BASE_URL: &str = "https://api.todoist.com";
const MAX_BODY_BYTES: usize = 512 * 1024;
const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Error)]
pub enum TodoistError {
    #[error("Todoist base URL must be a public https:// origin without credentials")]
    InvalidBaseUrl,
    #[error("Todoist API token is empty or contains invalid characters")]
    InvalidToken,
    #[error("invalid Todoist task: {0}")]
    InvalidTask(&'static str),
    #[error("Todoist refused the API token")]
    Unauthorized,
    #[error("Todoist rate limit reached")]
    RateLimited,
    #[error("Todoist answered HTTP {0}")]
    Http(u16),
    #[error("Todoist response was too large or unreadable")]
    BadResponse,
    #[error("could not reach Todoist")]
    Network,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewTask {
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due_string: Option<String>,
    /// Todoist API priority: 1 (normal) to 4 (urgent).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Task {
    pub id: String,
    pub content: String,
    #[serde(default)]
    pub url: Option<String>,
}

pub fn validate_base_url(raw: &str) -> Result<Url, TodoistError> {
    let url = Url::parse(raw.trim()).map_err(|_| TodoistError::InvalidBaseUrl)?;
    if url.scheme() != "https" || !allowed_hop(&url) {
        return Err(TodoistError::InvalidBaseUrl);
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(TodoistError::InvalidBaseUrl);
    }
    Ok(url)
}

pub fn validate_new_task(task: &NewTask) -> Result<(), TodoistError> {
    let content = task.content.trim();
    if content.is_empty() || content.len() > 500 || content.chars().any(char::is_control) {
        return Err(TodoistError::InvalidTask("content is empty, too long, or has control chars"));
    }
    if task.description.as_deref().is_some_and(|d| d.len() > 16_000) {
        return Err(TodoistError::InvalidTask("description exceeds 16 KB"));
    }
    if task
        .project_id
        .as_deref()
        .is_some_and(|id| id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
    {
        return Err(TodoistError::InvalidTask("project_id is invalid"));
    }
    if task.priority.is_some_and(|p| !(1..=4).contains(&p)) {
        return Err(TodoistError::InvalidTask("priority must be 1..=4"));
    }
    Ok(())
}

/// Builds a Todoist task payload from email metadata with safe source attribution.
pub fn task_from_email(
    subject: &str,
    from: &str,
    message_id: Option<&str>,
    due_string: Option<&str>,
    priority: Option<u8>,
) -> NewTask {
    let title = {
        let s = subject.replace(['\r', '\n'], " ");
        let trimmed = s.trim();
        if trimmed.is_empty() {
            "Follow up on email".to_owned()
        } else {
            trimmed.chars().take(200).collect()
        }
    };
    let mut desc = format!("From: {}", from.replace(['\r', '\n'], " "));
    if let Some(id) = message_id.map(str::trim).filter(|s| !s.is_empty()) {
        desc.push_str(&format!("\nMessage-ID: {}", id.replace(['\r', '\n'], " ")));
    }
    NewTask {
        content: title,
        description: Some(desc),
        project_id: None,
        due_string: due_string.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()),
        priority,
    }
}

pub fn parse_task(bytes: &[u8]) -> Result<Task, TodoistError> {
    serde_json::from_slice(bytes).map_err(|_| TodoistError::BadResponse)
}

/// Hardened HTTPS client for Todoist.
pub struct TodoistClient {
    base: Url,
    token: Zeroizing<String>,
    http: Client,
}

impl std::fmt::Debug for TodoistClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TodoistClient")
            .field("base", &self.base.as_str())
            .field("token", &"<redacted>")
            .finish()
    }
}

impl TodoistClient {
    pub fn new(base_url: &str, token: impl Into<String>) -> Result<Self, TodoistError> {
        let base = validate_base_url(base_url)?;
        let token = Zeroizing::new(token.into().trim().to_owned());
        if token.is_empty() || token.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(TodoistError::InvalidToken);
        }
        let http = Client::builder()
            .dns_resolver(Arc::new(PublicResolver))
            .redirect(reqwest::redirect::Policy::none())
            .https_only(true)
            .no_proxy()
            .timeout(TIMEOUT)
            .user_agent("kbox-integrations/todoist")
            .build()
            .map_err(|_| TodoistError::Network)?;
        Ok(Self { base, token, http })
    }

    pub async fn create_task(&self, task: &NewTask) -> Result<Task, TodoistError> {
        validate_new_task(task)?;
        let url = self
            .base
            .join("/rest/v2/tasks")
            .map_err(|_| TodoistError::InvalidBaseUrl)?;
        if !allowed_hop(&url) {
            return Err(TodoistError::InvalidBaseUrl);
        }
        let payload = serde_json::to_vec(task).map_err(|_| TodoistError::BadResponse)?;
        let res = self
            .http
            .post(url)
            .header(AUTHORIZATION, format!("Bearer {}", self.token.as_str()))
            .header(ACCEPT, "application/json")
            .header(CONTENT_TYPE, "application/json")
            .body(payload)
            .send()
            .await
            .map_err(|_| TodoistError::Network)?;
        match res.status() {
            s if s.is_success() => {
                let bytes = read_bounded(res, MAX_BODY_BYTES)
                    .await
                    .ok_or(TodoistError::BadResponse)?;
                parse_task(&bytes)
            }
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(TodoistError::Unauthorized),
            StatusCode::TOO_MANY_REQUESTS => Err(TodoistError::RateLimited),
            other => Err(TodoistError::Http(other.as_u16())),
        }
    }
}
