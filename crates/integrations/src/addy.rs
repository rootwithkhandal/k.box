//! Addy.io email alias client (create, list, activate, and deactivate aliases).

use std::sync::Arc;
use std::time::Duration;

use kbox_net::public_http::{PublicResolver, allowed_hop, read_bounded};
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use reqwest::{Client, Method, StatusCode};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;
use zeroize::Zeroizing;

pub const DEFAULT_BASE_URL: &str = "https://app.addy.io";
const MAX_BODY_BYTES: usize = 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Error)]
pub enum AddyError {
    #[error("Addy.io base URL must be a public https:// origin without credentials")]
    InvalidBaseUrl,
    #[error("Addy.io API token is empty or contains invalid characters")]
    InvalidToken,
    #[error("invalid Addy.io alias identifier")]
    InvalidAliasId,
    #[error("Addy.io alias request is invalid: {0}")]
    InvalidRequest(&'static str),
    #[error("Addy.io refused the API token")]
    Unauthorized,
    #[error("Addy.io rate limit reached")]
    RateLimited,
    #[error("Addy.io answered HTTP {0}")]
    Http(u16),
    #[error("Addy.io response was too large or unreadable")]
    BadResponse,
    #[error("could not reach Addy.io")]
    Network,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Alias {
    pub id: String,
    pub email: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub emails_forwarded: u64,
    #[serde(default)]
    pub emails_blocked: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewAlias {
    pub domain: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<AliasFormat>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_part: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AliasFormat {
    Uuid,
    RandomCharacters,
    RandomWords,
    Custom,
}

#[derive(Deserialize)]
struct ListEnvelope {
    data: Vec<Alias>,
}

#[derive(Deserialize)]
struct SingleEnvelope {
    data: Alias,
}

/// Validates and normalizes an Addy.io API base URL (`https://`, public host, no userinfo/query).
pub fn validate_base_url(raw: &str) -> Result<Url, AddyError> {
    let url = Url::parse(raw.trim()).map_err(|_| AddyError::InvalidBaseUrl)?;
    if url.scheme() != "https" || !allowed_hop(&url) {
        return Err(AddyError::InvalidBaseUrl);
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(AddyError::InvalidBaseUrl);
    }
    Ok(url)
}

/// Validates an alias ID before placing it into a URL path.
pub fn validate_alias_id(id: &str) -> Result<&str, AddyError> {
    let trimmed = id.trim();
    if trimmed.is_empty()
        || trimmed.len() > 128
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(AddyError::InvalidAliasId);
    }
    Ok(trimmed)
}

pub fn parse_alias_list(bytes: &[u8]) -> Result<Vec<Alias>, AddyError> {
    let env: ListEnvelope = serde_json::from_slice(bytes).map_err(|_| AddyError::BadResponse)?;
    Ok(env.data)
}

pub fn parse_alias(bytes: &[u8]) -> Result<Alias, AddyError> {
    let env: SingleEnvelope = serde_json::from_slice(bytes).map_err(|_| AddyError::BadResponse)?;
    Ok(env.data)
}

pub fn validate_new_alias(new: &NewAlias) -> Result<(), AddyError> {
    let domain = new.domain.trim();
    if domain.is_empty() || domain.contains('/') || domain.chars().any(char::is_whitespace) {
        return Err(AddyError::InvalidRequest("domain is invalid"));
    }
    if new.format == Some(AliasFormat::Custom)
        && new.local_part.as_deref().is_none_or(|p| p.trim().is_empty())
    {
        return Err(AddyError::InvalidRequest("custom format requires local_part"));
    }
    if new
        .description
        .as_deref()
        .is_some_and(|d| d.len() > 200 || d.chars().any(char::is_control))
    {
        return Err(AddyError::InvalidRequest("description is invalid"));
    }
    Ok(())
}

/// Hardened HTTPS client for Addy.io (never logs or exposes the API token in `Debug`).
pub struct AddyClient {
    base: Url,
    token: Zeroizing<String>,
    http: Client,
}

impl std::fmt::Debug for AddyClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AddyClient")
            .field("base", &self.base.as_str())
            .field("token", &"<redacted>")
            .finish()
    }
}

impl AddyClient {
    pub fn new(base_url: &str, token: impl Into<String>) -> Result<Self, AddyError> {
        let base = validate_base_url(base_url)?;
        let token = Zeroizing::new(token.into().trim().to_owned());
        if token.is_empty() || token.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(AddyError::InvalidToken);
        }
        let http = Client::builder()
            .dns_resolver(Arc::new(PublicResolver))
            .redirect(reqwest::redirect::Policy::none())
            .https_only(true)
            .no_proxy()
            .timeout(TIMEOUT)
            .user_agent("kbox-integrations/addy")
            .build()
            .map_err(|_| AddyError::Network)?;
        Ok(Self { base, token, http })
    }

    async fn send(
        &self,
        method: Method,
        path: &str,
        body: Option<Vec<u8>>,
    ) -> Result<Vec<u8>, AddyError> {
        let url = self.base.join(path).map_err(|_| AddyError::InvalidBaseUrl)?;
        if !allowed_hop(&url) {
            return Err(AddyError::InvalidBaseUrl);
        }
        let mut req = self
            .http
            .request(method, url)
            .header(AUTHORIZATION, format!("Bearer {}", self.token.as_str()))
            .header(ACCEPT, "application/json");
        if let Some(payload) = body {
            req = req.header(CONTENT_TYPE, "application/json").body(payload);
        }
        let res = req.send().await.map_err(|_| AddyError::Network)?;
        match res.status() {
            s if s.is_success() => read_bounded(res, MAX_BODY_BYTES)
                .await
                .ok_or(AddyError::BadResponse),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(AddyError::Unauthorized),
            StatusCode::TOO_MANY_REQUESTS => Err(AddyError::RateLimited),
            other => Err(AddyError::Http(other.as_u16())),
        }
    }

    pub async fn list_aliases(&self) -> Result<Vec<Alias>, AddyError> {
        let bytes = self.send(Method::GET, "/api/v1/aliases", None).await?;
        parse_alias_list(&bytes)
    }

    pub async fn create_alias(&self, new: &NewAlias) -> Result<Alias, AddyError> {
        validate_new_alias(new)?;
        let payload = serde_json::to_vec(new).map_err(|_| AddyError::BadResponse)?;
        let bytes = self
            .send(Method::POST, "/api/v1/aliases", Some(payload))
            .await?;
        parse_alias(&bytes)
    }

    pub async fn activate_alias(&self, id: &str) -> Result<Alias, AddyError> {
        let id = validate_alias_id(id)?;
        let payload = serde_json::to_vec(&serde_json::json!({ "id": id }))
            .map_err(|_| AddyError::BadResponse)?;
        let bytes = self
            .send(Method::POST, "/api/v1/active-aliases", Some(payload))
            .await?;
        parse_alias(&bytes)
    }

    pub async fn deactivate_alias(&self, id: &str) -> Result<(), AddyError> {
        let id = validate_alias_id(id)?;
        let path = format!("/api/v1/active-aliases/{id}");
        let _ = self.send(Method::DELETE, &path, None).await?;
        Ok(())
    }
}
