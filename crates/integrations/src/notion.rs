//! Opt-in Notion database page exporter (DNS-pinned HTTPS, redacted token).

use std::sync::Arc;
use std::time::Duration;

use kbox_net::public_http::{PublicResolver, allowed_hop, read_bounded};
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use reqwest::{Client, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use thiserror::Error;
use url::Url;
use zeroize::Zeroizing;

pub const DEFAULT_BASE_URL: &str = "https://api.notion.com";
const NOTION_VERSION: &str = "2022-06-28";
const MAX_BLOCK_CHARS: usize = 1_900;
const MAX_BODY_BYTES: usize = 512 * 1024;
const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Error)]
pub enum NotionError {
    #[error("Notion base URL must be a public https:// origin without credentials")]
    InvalidBaseUrl,
    #[error("Notion token is empty or contains invalid characters")]
    InvalidToken,
    #[error("invalid Notion database ID or page payload: {0}")]
    InvalidInput(&'static str),
    #[error("Notion refused the token")]
    Unauthorized,
    #[error("Notion rate limit reached")]
    RateLimited,
    #[error("Notion answered HTTP {0}")]
    Http(u16),
    #[error("Notion response was too large or unreadable")]
    BadResponse,
    #[error("could not reach Notion")]
    Network,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmailNote {
    pub database_id: String,
    pub title_property: String,
    pub title: String,
    pub from: String,
    pub message_id: Option<String>,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CreatedPage {
    pub id: String,
    #[serde(default)]
    pub url: Option<String>,
}

pub fn validate_base_url(raw: &str) -> Result<Url, NotionError> {
    let url = Url::parse(raw.trim()).map_err(|_| NotionError::InvalidBaseUrl)?;
    if url.scheme() != "https" || !allowed_hop(&url) {
        return Err(NotionError::InvalidBaseUrl);
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(NotionError::InvalidBaseUrl);
    }
    Ok(url)
}

pub fn validate_database_id(raw: &str) -> Result<&str, NotionError> {
    let id = raw.trim();
    if id.is_empty()
        || id.len() > 64
        || !id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
    {
        return Err(NotionError::InvalidInput("database_id must be a UUID/hex ID"));
    }
    Ok(id)
}

/// Builds a Notion `POST /v1/pages` JSON body clamped to Notion's text-block limit.
pub fn build_page_payload(note: &EmailNote) -> Result<Value, NotionError> {
    let db_id = validate_database_id(&note.database_id)?;
    let prop = note.title_property.trim();
    if prop.is_empty() || prop.len() > 64 {
        return Err(NotionError::InvalidInput("title_property is empty or too long"));
    }
    let title: String = note.title.replace(['\r', '\n'], " ").trim().chars().take(200).collect();
    if title.is_empty() {
        return Err(NotionError::InvalidInput("title is empty"));
    }
    let mut meta = format!("From: {}", note.from.replace(['\r', '\n'], " "));
    if let Some(id) = note.message_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        meta.push_str(&format!("\nMessage-ID: {}", id.replace(['\r', '\n'], " ")));
    }
    let meta: String = meta.chars().take(MAX_BLOCK_CHARS).collect();
    let summary: String = note.summary.chars().take(MAX_BLOCK_CHARS).collect();

    let mut children = vec![json!({
        "object": "block",
        "type": "paragraph",
        "paragraph": {
            "rich_text": [{ "type": "text", "text": { "content": meta } }]
        }
    })];
    if !summary.trim().is_empty() {
        children.push(json!({
            "object": "block",
            "type": "code",
            "code": {
                "language": "plain text",
                "rich_text": [{ "type": "text", "text": { "content": summary } }]
            }
        }));
    }

    Ok(json!({
        "parent": { "database_id": db_id },
        "properties": {
            prop: {
                "title": [{ "type": "text", "text": { "content": title } }]
            }
        },
        "children": children,
    }))
}

pub fn parse_created_page(bytes: &[u8]) -> Result<CreatedPage, NotionError> {
    serde_json::from_slice(bytes).map_err(|_| NotionError::BadResponse)
}

/// Hardened HTTPS client for Notion.
pub struct NotionClient {
    base: Url,
    token: Zeroizing<String>,
    http: Client,
}

impl std::fmt::Debug for NotionClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotionClient")
            .field("base", &self.base.as_str())
            .field("token", &"<redacted>")
            .finish()
    }
}

impl NotionClient {
    pub fn new(base_url: &str, token: impl Into<String>) -> Result<Self, NotionError> {
        let base = validate_base_url(base_url)?;
        let token = Zeroizing::new(token.into().trim().to_owned());
        if token.is_empty() || token.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(NotionError::InvalidToken);
        }
        let http = Client::builder()
            .dns_resolver(Arc::new(PublicResolver))
            .redirect(reqwest::redirect::Policy::none())
            .https_only(true)
            .no_proxy()
            .timeout(TIMEOUT)
            .user_agent("kbox-integrations/notion")
            .build()
            .map_err(|_| NotionError::Network)?;
        Ok(Self { base, token, http })
    }

    pub async fn create_email_page(&self, note: &EmailNote) -> Result<CreatedPage, NotionError> {
        let payload = serde_json::to_vec(&build_page_payload(note)?)
            .map_err(|_| NotionError::BadResponse)?;
        let url = self
            .base
            .join("/v1/pages")
            .map_err(|_| NotionError::InvalidBaseUrl)?;
        if !allowed_hop(&url) {
            return Err(NotionError::InvalidBaseUrl);
        }
        let res = self
            .http
            .post(url)
            .header(AUTHORIZATION, format!("Bearer {}", self.token.as_str()))
            .header("Notion-Version", NOTION_VERSION)
            .header(ACCEPT, "application/json")
            .header(CONTENT_TYPE, "application/json")
            .body(payload)
            .send()
            .await
            .map_err(|_| NotionError::Network)?;
        match res.status() {
            s if s.is_success() => {
                let bytes = read_bounded(res, MAX_BODY_BYTES)
                    .await
                    .ok_or(NotionError::BadResponse)?;
                parse_created_page(&bytes)
            }
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(NotionError::Unauthorized),
            StatusCode::TOO_MANY_REQUESTS => Err(NotionError::RateLimited),
            other => Err(NotionError::Http(other.as_u16())),
        }
    }
}
