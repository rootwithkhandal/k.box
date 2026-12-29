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

    /// One-tap burner alias generator for sign-up forms using random characters.
    pub async fn create_burner_alias(
        &self,
        domain: &str,
        site_label: Option<&str>,
    ) -> Result<Alias, AddyError> {
        let request = burner_alias_request(domain, site_label)?;
        self.create_alias(&request).await
    }
}

/// Builds a validated random-character burner alias request for one-tap sign-up use.
pub fn burner_alias_request(domain: &str, site_label: Option<&str>) -> Result<NewAlias, AddyError> {
    let description = site_label.and_then(|raw| {
        let clean: String = raw
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(180)
            .collect();
        (!clean.is_empty()).then(|| format!("burner: {clean}"))
    });
    let new = NewAlias {
        domain: domain.trim().to_owned(),
        description,
        format: Some(AliasFormat::RandomCharacters),
        local_part: None,
    };
    validate_new_alias(&new)?;
    Ok(new)
}

/// Saved counter snapshot for one canary alias.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanaryBaseline {
    pub alias_id: String,
    pub email: String,
    pub expected_forwarded: u64,
    pub expected_blocked: u64,
    /// Alert when forwarded or blocked volume increases by at least this delta.
    pub alert_delta: u64,
}

/// Raised when a canary alias receives unexpected mail or spam volume.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanaryAlert {
    pub alias_id: String,
    pub email: String,
    pub forwarded_delta: u64,
    pub blocked_delta: u64,
}

/// Compares live Addy.io aliases against configured canary baselines to detect leaked addresses.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct CanaryMonitor {
    baselines: Vec<CanaryBaseline>,
}

impl CanaryMonitor {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers or replaces a canary baseline for `alias`.
    pub fn watch(&mut self, alias: &Alias, alert_delta: u64) {
        let threshold = alert_delta.max(1);
        self.baselines.retain(|b| b.alias_id != alias.id);
        self.baselines.push(CanaryBaseline {
            alias_id: alias.id.clone(),
            email: alias.email.clone(),
            expected_forwarded: alias.emails_forwarded,
            expected_blocked: alias.emails_blocked,
            alert_delta: threshold,
        });
    }

    /// Returns alerts for every watched canary whose forwarded or blocked count jumped above its
    /// threshold since baseline registration (or last `acknowledge`).
    pub fn check(&self, aliases: &[Alias]) -> Vec<CanaryAlert> {
        let mut alerts = Vec::new();
        for baseline in &self.baselines {
            let Some(alias) = aliases.iter().find(|a| a.id == baseline.alias_id) else {
                continue;
            };
            let forwarded_delta = alias
                .emails_forwarded
                .saturating_sub(baseline.expected_forwarded);
            let blocked_delta = alias
                .emails_blocked
                .saturating_sub(baseline.expected_blocked);
            if forwarded_delta >= baseline.alert_delta || blocked_delta >= baseline.alert_delta {
                alerts.push(CanaryAlert {
                    alias_id: baseline.alias_id.clone(),
                    email: alias.email.clone(),
                    forwarded_delta,
                    blocked_delta,
                });
            }
        }
        alerts
    }

    /// Advances the baseline for one alias after the user acknowledges an alert.
    pub fn acknowledge(&mut self, alias: &Alias) {
        if let Some(baseline) = self.baselines.iter_mut().find(|b| b.alias_id == alias.id) {
            baseline.expected_forwarded = alias.emails_forwarded;
            baseline.expected_blocked = alias.emails_blocked;
        }
    }

    pub fn baselines(&self) -> &[CanaryBaseline] {
        &self.baselines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_validated_burner_alias_request() {
        let req = burner_alias_request("alias.example.com", Some("example-signup\r\n")).unwrap();
        assert_eq!(req.format, Some(AliasFormat::RandomCharacters));
        assert_eq!(req.description.as_deref(), Some("burner: example-signup"));
        assert!(burner_alias_request("bad domain/path", None).is_err());
    }

    #[test]
    fn canary_monitor_flags_unexpected_volume_and_acknowledges() {
        let initial = Alias {
            id: "canary-1".into(),
            email: "canary@alias.example.com".into(),
            description: Some("vendor-a".into()),
            active: true,
            emails_forwarded: 1,
            emails_blocked: 0,
        };
        let mut monitor = CanaryMonitor::new();
        monitor.watch(&initial, 2);
        assert!(monitor.check(&[initial.clone()]).is_empty());

        let leaked = Alias {
            emails_forwarded: 4,
            emails_blocked: 1,
            ..initial.clone()
        };
        let alerts = monitor.check(&[leaked.clone()]);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].forwarded_delta, 3);
        assert_eq!(alerts[0].blocked_delta, 1);

        monitor.acknowledge(&leaked);
        assert!(monitor.check(&[leaked]).is_empty());
    }
}
